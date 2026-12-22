//! Which faces look alike: the faces nobody has named in groups of one
//! person each, as far as can be told, and for each group the people it
//! could be, from the faces that do have a name.
//!
//! Nothing here gives a face a name. A group is a row of faces to be
//! named at once, and a suggestion a question the user answers.
//!
//! Faces are put together by how alike they are on average: a face joins
//! the group whose faces it is closest to, taken together, if that is
//! close enough, and two groups become one when their faces are. A group
//! only ever grows, or loses a face that got a name or went with its
//! photo: it is never taken apart and made again, so what is on the
//! screen stays where it is while more faces come. The price is that the
//! groups depend on the order the faces came in, a little. They are the
//! same for the same order.
//!
//! A person is not one likeness but several: the named faces of each are
//! grouped the same way, and somebody photographed as a child and as a
//! grandparent is a few groups, not one blur of them all. A group of
//! unnamed faces is as close to a person as to the nearest of those.
//!
//! Each comparison is with a group's faces taken together, one sum for
//! each group, so a new face costs as many multiplications as there are
//! groups, not faces. That is still most of a millisecond for each face
//! of a library with a hundred thousand of them unnamed, so the groups
//! are also kept in a file ([`save_groups`]): told of a face again at
//! the next start, it goes straight back to the faces it was with.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use picasa_format::Rect64;

use crate::recognise::{self, Embedding, SIZE};

/// A face: a part of a photo, as the ini would have it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FaceId {
    pub photo: PathBuf,
    pub rect: Rect64,
}

impl FaceId {
    fn edges(&self) -> [u16; 4] {
        [
            self.rect.left,
            self.rect.top,
            self.rect.right,
            self.rect.bottom,
        ]
    }
}

impl std::hash::Hash for FaceId {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.photo.hash(state);
        self.edges().hash(state);
    }
}

impl Ord for FaceId {
    fn cmp(&self, other: &Self) -> Ordering {
        (&self.photo, self.edges()).cmp(&(&other.photo, other.edges()))
    }
}

impl PartialOrd for FaceId {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// What is known of a face that can be compared with others.
#[derive(Debug, Clone, PartialEq)]
pub struct Known {
    pub id: FaceId,
    pub embedding: Embedding,
    /// Whose it is, if somebody said.
    pub name: Option<String>,
    /// The people somebody said it is not.
    pub rejected: Vec<String>,
    /// Taken out of its group by hand: it stays on its own.
    pub apart: bool,
}

/// How alike is alike enough, as a cosine (see [`Embedding::cosine`]),
/// taken as the average over the faces of the groups compared.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Thresholds {
    /// For faces nobody named to be shown as one group.
    pub group: f32,
    /// For a person to be suggested for a group.
    pub suggest: f32,
}

/// The defaults, chosen on the photographs described in docs/faces.md.
impl Default for Thresholds {
    fn default() -> Self {
        Thresholds {
            group: 0.50,
            suggest: 0.40,
        }
    }
}

/// The least and the most a threshold can usefully be set to: under the
/// first, strangers are put together; over the second, a person is not
/// even put together with themselves.
pub const LEAST: f32 = 0.30;
pub const MOST: f32 = 0.80;

/// How alike the named faces of one person must be to count as one look
/// of theirs. Not for the user to set: it is about how a person is
/// remembered, not about what is shown.
pub const LOOKS: f32 = 0.50;

/// The people kept as possible for a group, at most.
const CANDIDATES: usize = 3;

/// Rows of a pool beyond which they are compared with on several
/// threads: under it, starting the threads takes longer than the work.
const MANY: usize = 16_384;

type Vector = [f32; SIZE];

/// Of length one, so that a product of two is their cosine and a sum of
/// several stands for their average.
fn vector(embedding: &Embedding) -> Vector {
    let numbers = embedding.0.map(f32::from);
    let length = dot(&numbers, &numbers).sqrt().max(f32::EPSILON);
    numbers.map(|number| number / length)
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    // Eight sums side by side, which the compiler can do at once; one
    // running sum it must add to in order.
    let mut lanes = [0f32; 8];
    for (a, b) in a.as_chunks::<8>().0.iter().zip(b.as_chunks::<8>().0) {
        for lane in 0..8 {
            lanes[lane] += a[lane] * b[lane];
        }
    }
    lanes.iter().sum()
}

/// Groups of faces of one kind: those nobody named, or those of one
/// person. One row for each group.
#[derive(Debug, Default)]
struct Pool {
    ids: Vec<u64>,
    /// The sum of each group's faces, a row after another.
    sums: Vec<f32>,
    members: Vec<Vec<Arc<FaceId>>>,
    /// A group of one face that is to stay so.
    apart: Vec<bool>,
    rows: HashMap<u64, usize>,
}

impl Pool {
    fn len(&self) -> usize {
        self.ids.len()
    }

    fn sum(&self, row: usize) -> &[f32] {
        &self.sums[row * SIZE..(row + 1) * SIZE]
    }

    #[expect(clippy::cast_precision_loss, reason = "a count of faces")]
    fn count(&self, row: usize) -> f32 {
        self.members[row].len() as f32
    }

    fn push(&mut self, id: u64, face: Arc<FaceId>, vector: &Vector, apart: bool) {
        self.rows.insert(id, self.ids.len());
        self.ids.push(id);
        self.sums.extend_from_slice(vector);
        self.members.push(vec![face]);
        self.apart.push(apart);
    }

    fn add(&mut self, row: usize, face: Arc<FaceId>, vector: &Vector) {
        for (sum, part) in self.sums[row * SIZE..(row + 1) * SIZE]
            .iter_mut()
            .zip(vector)
        {
            *sum += part;
        }
        self.members[row].push(face);
    }

    /// Takes a face out of its group, and the group away if that leaves
    /// it empty. Says whether the group is still there.
    fn take(&mut self, row: usize, face: &FaceId, vector: &Vector) -> bool {
        for (sum, part) in self.sums[row * SIZE..(row + 1) * SIZE]
            .iter_mut()
            .zip(vector)
        {
            *sum -= part;
        }
        self.members[row].retain(|member| **member != *face);
        if self.members[row].is_empty() {
            self.remove(row);
            return false;
        }
        true
    }

    fn remove(&mut self, row: usize) {
        let last = self.len() - 1;
        self.rows.remove(&self.ids[row]);
        self.ids.swap_remove(row);
        self.members.swap_remove(row);
        self.apart.swap_remove(row);
        if row != last {
            let (head, tail) = self.sums.split_at_mut(last * SIZE);
            head[row * SIZE..(row + 1) * SIZE].copy_from_slice(&tail[..SIZE]);
            self.rows.insert(self.ids[row], row);
        }
        self.sums.truncate(last * SIZE);
    }

    /// The group that `vector`, the sum of `count` faces, is most like
    /// on average, and how much: a cosine. Not `except`, and none that
    /// is to stay as it is. Of two as alike, the older.
    fn nearest(&self, vector: &Vector, count: f32, except: Option<usize>) -> Option<(usize, f32)> {
        let best_of = |rows: std::ops::Range<usize>| {
            let mut best: Option<(usize, f32)> = None;
            for row in rows {
                if self.apart[row] || Some(row) == except {
                    continue;
                }
                let likeness = dot(vector, self.sum(row)) / (count * self.count(row));
                let better = best.is_none_or(|(other, most)| match likeness.total_cmp(&most) {
                    Ordering::Greater => true,
                    Ordering::Equal => self.ids[row] < self.ids[other],
                    Ordering::Less => false,
                });
                if better {
                    best = Some((row, likeness));
                }
            }
            best
        };
        if self.len() < MANY {
            return best_of(0..self.len());
        }
        let threads = std::thread::available_parallelism().map_or(2, |n| n.get().clamp(2, 8));
        let share = self.len().div_ceil(threads);
        let found: Vec<Option<(usize, f32)>> = std::thread::scope(|scope| {
            let parts: Vec<_> = (0..self.len())
                .step_by(share)
                .map(|start| scope.spawn(move || best_of(start..(start + share).min(self.len()))))
                .collect();
            parts
                .into_iter()
                .map(|part| part.join().unwrap_or(None))
                .collect()
        });
        found
            .into_iter()
            .flatten()
            .reduce(|a, b| match b.1.total_cmp(&a.1) {
                Ordering::Greater => b,
                Ordering::Equal if self.ids[b.0] < self.ids[a.0] => b,
                _ => a,
            })
    }

    fn sum_of(&self, row: usize) -> Vector {
        let mut sum = [0f32; SIZE];
        sum.copy_from_slice(self.sum(row));
        sum
    }
}

#[derive(Debug)]
struct Face {
    embedding: Embedding,
    name: Option<String>,
    rejected: Vec<String>,
    apart: bool,
    /// The group it is in, in the pool of its kind.
    group: u64,
}

/// Faces nobody named that look like one person's.
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    /// The same for as long as the group is there, whatever joins it.
    pub id: u64,
    /// In the order they joined.
    pub faces: Vec<Arc<FaceId>>,
    /// The people it could be, the likeliest first, each with how alike.
    pub candidates: Vec<(Arc<str>, f32)>,
}

/// What there is to show, as it was when it was asked for.
#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    /// The largest first; of two as large, the older.
    pub groups: Vec<Group>,
    /// For each face that could be somebody's: where its group is.
    by_face: HashMap<Arc<FaceId>, (usize, Vec<Arc<str>>)>,
    suggested: BTreeMap<Arc<str>, Vec<(Arc<FaceId>, f32)>>,
}

impl Snapshot {
    /// The people a face could be, the likeliest first, without those
    /// somebody said it is not.
    pub fn candidates<'a>(
        &'a self,
        face: &FaceId,
    ) -> impl Iterator<Item = (&'a str, f32)> + use<'a> {
        let found = self.by_face.get(face);
        found.into_iter().flat_map(|(group, rejected)| {
            let candidates = self.groups[*group].candidates.iter();
            candidates
                .filter(|(name, _)| !rejected.contains(name))
                .map(|(name, likeness)| (&**name, *likeness))
        })
    }

    /// The faces that could be a person's and nobody else's sooner, the
    /// likeliest first.
    #[must_use]
    pub fn suggested(&self, person: &str) -> &[(Arc<FaceId>, f32)] {
        self.suggested.get(person).map_or(&[], Vec::as_slice)
    }

    /// The people for whom there is a face to ask about.
    pub fn people(&self) -> impl Iterator<Item = &str> {
        self.suggested.keys().map(|name| &**name)
    }
}

#[derive(Debug)]
pub struct Likeness {
    thresholds: Thresholds,
    looks: f32,
    faces: HashMap<Arc<FaceId>, Face>,
    by_folder: HashMap<PathBuf, Vec<Arc<FaceId>>>,
    unnamed: Pool,
    people: BTreeMap<Arc<str>, Pool>,
    next_id: u64,
    /// For each group of unnamed faces, the people it is at least
    /// [`LEAST`] like, with how much; kept from one question to the next
    /// and worked out again only for what changed.
    scores: HashMap<u64, Vec<(Arc<str>, f32)>>,
    stale_groups: HashSet<u64>,
    stale_people: HashSet<Arc<str>>,
    /// The group each unnamed face was in when the groups were last
    /// kept, by the place of the group in that list.
    remembered: HashMap<FaceId, usize>,
    /// The groups of that list that are there again, by their place.
    restored: HashMap<usize, u64>,
}

impl Default for Likeness {
    fn default() -> Self {
        Likeness::new(Thresholds::default())
    }
}

impl Likeness {
    #[must_use]
    pub fn new(thresholds: Thresholds) -> Self {
        Likeness {
            thresholds,
            looks: LOOKS,
            faces: HashMap::new(),
            by_folder: HashMap::new(),
            unnamed: Pool::default(),
            people: BTreeMap::new(),
            next_id: 0,
            scores: HashMap::new(),
            stale_groups: HashSet::new(),
            stale_people: HashSet::new(),
            remembered: HashMap::new(),
            restored: HashMap::new(),
        }
    }

    /// Takes the groups as they were at the end of another run, from
    /// [`load_groups`]: a face of theirs that is told of again, still
    /// without a name, joins the faces it was with then without being
    /// compared with any.
    pub fn remember(&mut self, groups: Vec<Vec<FaceId>>) {
        self.restored.clear();
        self.remembered = groups
            .into_iter()
            .enumerate()
            .flat_map(|(place, faces)| faces.into_iter().map(move |face| (face, place)))
            .collect();
    }

    /// Lets go of what [`Likeness::remember`] took and no face claimed:
    /// faces that are no more.
    pub fn forget_remembered(&mut self) {
        self.remembered = HashMap::new();
        self.restored = HashMap::new();
    }

    /// With another answer than [`LOOKS`] to how alike the faces of one
    /// look of a person are: for measuring what that changes.
    #[must_use]
    pub fn with_looks(mut self, looks: f32) -> Self {
        self.looks = looks;
        self
    }

    #[must_use]
    pub fn thresholds(&self) -> Thresholds {
        self.thresholds
    }

    /// How many faces are compared.
    #[must_use]
    pub fn len(&self) -> usize {
        self.faces.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.faces.is_empty()
    }

    /// Changing how alike the faces of a group must be makes the groups
    /// again from nothing, in an order that does not depend on how they
    /// came: this is the one time they are all taken apart.
    pub fn set_thresholds(&mut self, thresholds: Thresholds) {
        let regroup = thresholds.group.to_bits() != self.thresholds.group.to_bits();
        self.thresholds = thresholds;
        if !regroup {
            return;
        }
        let mut loose: Vec<Arc<FaceId>> = self
            .faces
            .iter()
            .filter(|(_, face)| face.name.is_none())
            .map(|(id, _)| id.clone())
            .collect();
        loose.sort();
        self.unnamed = Pool::default();
        self.scores.clear();
        self.stale_groups.clear();
        self.forget_remembered();
        for id in loose {
            if let Some(face) = self.faces.get(&id) {
                let (embedding, apart) = (face.embedding, face.apart);
                let group = self.place(None, &id, &embedding, apart);
                if let Some(face) = self.faces.get_mut(&id) {
                    face.group = group;
                }
            }
        }
    }

    /// Takes the faces of the photos of one folder for all there are in
    /// it: those not among them are let go of, and those already known
    /// as they are given stay where they are.
    pub fn set_folder(&mut self, folder: &Path, faces: Vec<Known>) {
        let before = self.by_folder.remove(folder).unwrap_or_default();
        let given: HashSet<&FaceId> = faces.iter().map(|face| &face.id).collect();
        for id in &before {
            if !given.contains(&**id) {
                self.forget(id);
            }
        }
        let mut now = Vec::with_capacity(faces.len());
        let mut listed = HashSet::new();
        for known in faces {
            let id = match self.faces.get_key_value(&known.id) {
                Some((id, _)) => id.clone(),
                None => Arc::new(known.id),
            };
            if !listed.insert(id.clone()) {
                continue;
            }
            let same = self.faces.get_mut(&id).is_some_and(|face| {
                let same = face.embedding == known.embedding
                    && face.name == known.name
                    && face.apart == known.apart;
                if same {
                    face.rejected.clone_from(&known.rejected);
                }
                same
            });
            if !same {
                self.forget(&id);
                let name = known.name.as_deref();
                let group = self.place(name, &id, &known.embedding, known.apart);
                self.faces.insert(
                    id.clone(),
                    Face {
                        embedding: known.embedding,
                        name: known.name,
                        rejected: known.rejected,
                        apart: known.apart,
                        group,
                    },
                );
            }
            now.push(id);
        }
        if !now.is_empty() {
            self.by_folder.insert(folder.to_owned(), now);
        }
    }

    /// Lets go of the faces of every folder but those for which `keep`
    /// says otherwise.
    pub fn retain_folders(&mut self, keep: impl Fn(&Path) -> bool) {
        let gone: Vec<PathBuf> = self
            .by_folder
            .keys()
            .filter(|folder| !keep(folder))
            .cloned()
            .collect();
        for folder in gone {
            self.set_folder(&folder, Vec::new());
        }
    }

    fn forget(&mut self, id: &FaceId) {
        let Some(face) = self.faces.remove(id) else {
            return;
        };
        let vector = vector(&face.embedding);
        match face.name {
            None => {
                if let Some(&row) = self.unnamed.rows.get(&face.group) {
                    if self.unnamed.take(row, id, &vector) {
                        self.stale_groups.insert(face.group);
                    } else {
                        self.scores.remove(&face.group);
                        self.stale_groups.remove(&face.group);
                    }
                }
            }
            Some(name) => {
                let Some((name, pool)) = self.people.get_key_value(name.as_str()) else {
                    return;
                };
                let name = name.clone();
                if let Some(&row) = pool.rows.get(&face.group)
                    && let Some(pool) = self.people.get_mut(&name)
                {
                    pool.take(row, id, &vector);
                    if pool.len() == 0 {
                        self.people.remove(&name);
                    }
                }
                self.stale_people.insert(name);
            }
        }
    }

    /// Puts a face among the unnamed ones, or among those of a person,
    /// and says which group it came to be in.
    fn place(
        &mut self,
        name: Option<&str>,
        id: &Arc<FaceId>,
        embedding: &Embedding,
        apart: bool,
    ) -> u64 {
        let vector = vector(embedding);
        let was_in = name.is_none().then(|| self.remembered.remove(&**id));
        if let Some(place) = was_in.flatten().filter(|_| !apart) {
            let group = self.restored.get(&place).copied();
            let row = group.and_then(|group| self.unnamed.rows.get(&group).copied());
            let group = if let (Some(group), Some(row)) = (group, row) {
                self.unnamed.add(row, id.clone(), &vector);
                group
            } else {
                let group = self.next_id;
                self.next_id += 1;
                self.unnamed.push(group, id.clone(), &vector, false);
                self.restored.insert(place, group);
                group
            };
            self.stale_groups.insert(group);
            return group;
        }
        let (pool, enough) = match name {
            None => (&mut self.unnamed, self.thresholds.group),
            Some(name) => {
                let known = self
                    .people
                    .get_key_value(name)
                    .map(|(name, _)| name.clone());
                let name = known.unwrap_or_else(|| Arc::from(name));
                self.stale_people.insert(name.clone());
                (self.people.entry(name).or_default(), self.looks)
            }
        };
        let joined = (!apart)
            .then(|| pool.nearest(&vector, 1.0, None))
            .flatten()
            .filter(|(_, likeness)| *likeness >= enough);
        let Some((mut row, _)) = joined else {
            let group = self.next_id;
            self.next_id += 1;
            pool.push(group, id.clone(), &vector, apart);
            if name.is_none() {
                self.stale_groups.insert(group);
            }
            return group;
        };
        pool.add(row, id.clone(), &vector);
        // The group it joined may now be like another: the two are one,
        // under the name of the larger, or of the older of two as large.
        let mut gone = Vec::new();
        loop {
            let sum = pool.sum_of(row);
            let near = pool.nearest(&sum, pool.count(row), Some(row));
            let Some((other, _)) = near.filter(|(_, likeness)| *likeness >= enough) else {
                break;
            };
            let (sizes, ids) = (
                (pool.members[row].len(), pool.members[other].len()),
                (pool.ids[row], pool.ids[other]),
            );
            let (into, from) = if sizes.0 > sizes.1 || (sizes.0 == sizes.1 && ids.0 < ids.1) {
                (row, other)
            } else {
                (other, row)
            };
            let moved = std::mem::take(&mut pool.members[from]);
            let sum = pool.sum_of(from);
            for (to, part) in pool.sums[into * SIZE..(into + 1) * SIZE]
                .iter_mut()
                .zip(&sum)
            {
                *to += part;
            }
            let (kept, lost) = (pool.ids[into], pool.ids[from]);
            pool.members[into].extend(moved.iter().cloned());
            pool.remove(from);
            gone.push((lost, kept, moved));
            row = pool.rows[&kept];
        }
        let group = pool.ids[row];
        for (lost, kept, moved) in gone {
            for member in moved {
                if let Some(face) = self.faces.get_mut(&member) {
                    face.group = kept;
                }
            }
            if name.is_none() {
                self.scores.remove(&lost);
                self.stale_groups.remove(&lost);
            }
        }
        if name.is_none() {
            self.stale_groups.insert(group);
        }
        group
    }

    /// How alike a group of unnamed faces and a person are: as alike as
    /// the group and the look of the person nearest to it.
    fn score(sum: &Vector, count: f32, person: &Pool) -> f32 {
        let looks = 0..person.len();
        let scores = looks.map(|row| dot(sum, person.sum(row)) / (count * person.count(row)));
        scores.fold(f32::MIN, f32::max)
    }

    /// Brings the people each group could be up to date with what came
    /// and went since the last time.
    fn settle(&mut self) {
        let stale_people = std::mem::take(&mut self.stale_people);
        let stale_groups = std::mem::take(&mut self.stale_groups);
        if !stale_people.is_empty() {
            for row in 0..self.unnamed.len() {
                let group = self.unnamed.ids[row];
                if stale_groups.contains(&group) {
                    continue;
                }
                let (sum, count) = (self.unnamed.sum_of(row), self.unnamed.count(row));
                let mut scores = self.scores.remove(&group).unwrap_or_default();
                scores.retain(|(name, _)| !stale_people.contains(name));
                for name in &stale_people {
                    if let Some(person) = self.people.get(name) {
                        let score = Self::score(&sum, count, person);
                        if score >= LEAST {
                            scores.push((name.clone(), score));
                        }
                    }
                }
                if !scores.is_empty() {
                    self.scores.insert(group, scores);
                }
            }
        }
        for group in stale_groups {
            let Some(&row) = self.unnamed.rows.get(&group) else {
                continue;
            };
            let (sum, count) = (self.unnamed.sum_of(row), self.unnamed.count(row));
            let people = self.people.iter();
            let scores: Vec<(Arc<str>, f32)> = people
                .map(|(name, person)| (name.clone(), Self::score(&sum, count, person)))
                .filter(|(_, score)| *score >= LEAST)
                .collect();
            if scores.is_empty() {
                self.scores.remove(&group);
            } else {
                self.scores.insert(group, scores);
            }
        }
    }

    /// The groups and the suggestions as they are now.
    pub fn snapshot(&mut self) -> Snapshot {
        self.settle();
        let mut order: Vec<usize> = (0..self.unnamed.len()).collect();
        order.sort_by_key(|&row| {
            (
                std::cmp::Reverse(self.unnamed.members[row].len()),
                self.unnamed.ids[row],
            )
        });
        let mut snapshot = Snapshot::default();
        for row in order {
            let id = self.unnamed.ids[row];
            let mut candidates: Vec<(Arc<str>, f32)> = self
                .scores
                .get(&id)
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .filter(|(_, score)| *score >= self.thresholds.suggest)
                .collect();
            candidates.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            candidates.truncate(CANDIDATES);
            let faces = self.unnamed.members[row].clone();
            if !candidates.is_empty() {
                let at = snapshot.groups.len();
                for id in &faces {
                    let rejected: Vec<Arc<str>> = self.faces.get(id).map_or_default(|face| {
                        let rejected = face.rejected.iter();
                        rejected.map(|name| Arc::from(name.as_str())).collect()
                    });
                    let first = candidates.iter().find(|(name, _)| !rejected.contains(name));
                    if let Some((name, score)) = first {
                        let asked = snapshot.suggested.entry(name.clone()).or_default();
                        asked.push((id.clone(), *score));
                    }
                    snapshot.by_face.insert(id.clone(), (at, rejected));
                }
            }
            snapshot.groups.push(Group {
                id,
                faces,
                candidates,
            });
        }
        for asked in snapshot.suggested.values_mut() {
            asked.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        }
        snapshot
    }
}

/// Followed by a number that changes whenever the layout of the file
/// does.
const GROUPS_MAGIC: &[u8] = b"mosaic-groups\x00\x01";

fn checksum(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Writes the groups of unnamed faces to a file, with how alike the
/// faces of a group had to be: like the cache of what was found in the
/// photos, it only saves working it all out again.
pub fn save_groups(file: &Path, threshold: f32, groups: &[Group]) -> io::Result<()> {
    let mut out = GROUPS_MAGIC.to_vec();
    out.extend(recognise::VERSION.to_le_bytes());
    out.extend(threshold.to_le_bytes());
    for group in groups {
        let faces: Vec<(&str, &FaceId)> = group
            .faces
            .iter()
            .filter_map(|face| Some((face.photo.to_str()?, &**face)))
            .collect();
        out.extend(u32::try_from(faces.len()).unwrap_or(u32::MAX).to_le_bytes());
        for (path, face) in faces {
            out.extend(u32::try_from(path.len()).unwrap_or(u32::MAX).to_le_bytes());
            out.extend(path.as_bytes());
            for edge in face.edges() {
                out.extend(edge.to_le_bytes());
            }
        }
    }
    out.extend(checksum(&out).to_le_bytes());
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // In one step, so a crash cannot leave half of it.
    let temporary = file.with_extension("tmp");
    std::fs::write(&temporary, &out)?;
    std::fs::rename(temporary, file)
}

/// Reads what [`save_groups`] wrote. Nothing if the file is missing or
/// damaged, or was written for another recogniser or another threshold:
/// then the faces are compared again, which is all it costs.
#[must_use]
pub fn load_groups(file: &Path, threshold: f32) -> Vec<Vec<FaceId>> {
    let read = || -> Option<Vec<Vec<FaceId>>> {
        let bytes = std::fs::read(file).ok()?;
        let (body, sum) = bytes.split_last_chunk::<8>()?;
        if checksum(body) != u64::from_le_bytes(*sum) {
            return None;
        }
        let mut data = body.strip_prefix(GROUPS_MAGIC)?;
        let mut take = |count: usize| {
            let (head, rest) = data.split_at_checked(count)?;
            data = rest;
            Some(head)
        };
        let u32_of = |bytes: &[u8]| bytes.try_into().ok().map(u32::from_le_bytes);
        let u16_of = |bytes: &[u8]| bytes.try_into().ok().map(u16::from_le_bytes);
        if u32_of(take(4)?)? != recognise::VERSION || u32_of(take(4)?)? != threshold.to_bits() {
            return None;
        }
        let mut groups = Vec::new();
        while let Some(count) = take(4) {
            let mut faces = Vec::new();
            for _ in 0..u32_of(count)? {
                let length = u32_of(take(4)?)? as usize;
                let photo = PathBuf::from(std::str::from_utf8(take(length)?).ok()?);
                let mut edges = [0u16; 4];
                for edge in &mut edges {
                    *edge = u16_of(take(2)?)?;
                }
                let [left, top, right, bottom] = edges;
                faces.push(FaceId {
                    photo,
                    rect: Rect64 {
                        left,
                        top,
                        right,
                        bottom,
                    },
                });
            }
            groups.push(faces);
        }
        Some(groups)
    };
    read().unwrap_or_default()
}
