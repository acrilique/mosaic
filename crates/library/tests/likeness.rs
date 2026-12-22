//! Which faces are put together and who is suggested for them, on faces
//! made up so that how alike any two are is known exactly.

use std::path::{Path, PathBuf};

use mosaic_library::likeness::{self, FaceId, Known, Likeness, Snapshot, Thresholds};
use mosaic_library::recognise::{Embedding, SIZE};
use picasa_format::Rect64;

/// A face made of so much of each of some directions, of which there
/// are as many as a face has numbers, all at right angles: the rows of
/// a Hadamard matrix, so that no number of a face is large, as none is
/// in a real one.
fn toward(parts: &[(usize, f32)]) -> Embedding {
    let mut raw = [0.0; SIZE];
    for &(direction, much) in parts {
        assert!(direction < SIZE);
        for (at, number) in raw.iter_mut().enumerate() {
            let sign = if (direction & at).count_ones() % 2 == 0 {
                1.0
            } else {
                -1.0
            };
            *number += much * sign;
        }
    }
    Embedding::from_raw(&raw)
}

/// A face of somebody: `person` and `shot` each pick a direction of
/// their own, and `alike` says how much of the face is the person.
/// Two shots of one person are `alike` squared alike, and faces of two
/// people not at all.
fn looks(person: usize, shot: usize, alike: f32) -> Embedding {
    assert!(person < 28 && shot < 100);
    toward(&[(person, alike), (28 + shot, (1.0 - alike * alike).sqrt())])
}

/// Two shots of one person are 0.64 alike.
const SAME: f32 = 0.8;

fn id(photo: &str, face: u16) -> FaceId {
    FaceId {
        photo: PathBuf::from(photo),
        rect: Rect64 {
            left: face,
            top: 0,
            right: face + 10,
            bottom: 10,
        },
    }
}

fn face(photo: &str, embedding: Embedding, name: Option<&str>) -> Known {
    Known {
        id: id(photo, 0),
        embedding,
        name: name.map(str::to_owned),
        rejected: Vec::new(),
        apart: false,
    }
}

/// Each face in a folder of its own, as if it had just been found.
fn add(engine: &mut Likeness, known: Known) {
    let folder = known.id.photo.with_extension("");
    engine.set_folder(&folder, vec![known]);
}

/// The photos of each group, as the groups are listed.
fn groups(snapshot: &Snapshot) -> Vec<Vec<String>> {
    let photos = |faces: &[std::sync::Arc<FaceId>]| {
        let names = faces.iter().map(|face| face.photo.display().to_string());
        names.collect()
    };
    let groups = snapshot.groups.iter();
    groups.map(|group| photos(&group.faces)).collect()
}

fn candidates(snapshot: &Snapshot, photo: &str) -> Vec<(String, f32)> {
    let found = snapshot.candidates(&id(photo, 0));
    found
        .map(|(name, score)| (name.to_owned(), score))
        .collect()
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.02
}

#[test]
fn made_up_faces_are_as_alike_as_they_were_made() {
    let (a, b) = (looks(0, 0, SAME), looks(0, 1, SAME));
    assert!(near(a.cosine(&b), 0.64), "{}", a.cosine(&b));
    assert!(near(a.cosine(&a), 1.0));
    assert!(near(a.cosine(&looks(1, 2, SAME)), 0.0));
}

#[test]
fn faces_that_look_alike_are_grouped_as_they_come() {
    let mut engine = Likeness::default();
    assert!(engine.is_empty());
    add(&mut engine, face("/a1", looks(0, 0, SAME), None));
    add(&mut engine, face("/b1", looks(1, 1, SAME), None));
    add(&mut engine, face("/a2", looks(0, 2, SAME), None));
    let first = engine.snapshot();
    assert_eq!(groups(&first), [vec!["/a1", "/a2"], vec!["/b1"]]);

    // More faces come: the groups that were there are the same groups,
    // with their faces in the order they had, and only grow.
    add(&mut engine, face("/c1", looks(2, 3, SAME), None));
    add(&mut engine, face("/b2", looks(1, 4, SAME), None));
    add(&mut engine, face("/a3", looks(0, 5, SAME), None));
    add(&mut engine, face("/b3", looks(1, 6, SAME), None));
    let later = engine.snapshot();
    assert_eq!(
        groups(&later),
        [
            vec!["/a1", "/a2", "/a3"],
            vec!["/b1", "/b2", "/b3"],
            vec!["/c1"]
        ]
    );
    assert_eq!(later.groups[0].id, first.groups[0].id);
    assert_eq!(later.groups[1].id, first.groups[1].id);
    assert_eq!(engine.len(), 7);

    // The same faces in the same order give the same groups.
    let mut again = Likeness::default();
    for (photo, person, shot) in [
        ("/a1", 0, 0),
        ("/b1", 1, 1),
        ("/a2", 0, 2),
        ("/c1", 2, 3),
        ("/b2", 1, 4),
        ("/a3", 0, 5),
        ("/b3", 1, 6),
    ] {
        add(&mut again, face(photo, looks(person, shot, SAME), None));
    }
    assert_eq!(again.snapshot().groups, later.groups);

    // A face that goes with its photo leaves its group; the last one
    // takes the group with it.
    engine.set_folder(Path::new("/a2"), Vec::new());
    engine.set_folder(Path::new("/c1"), Vec::new());
    let fewer = engine.snapshot();
    assert_eq!(
        groups(&fewer),
        [vec!["/b1", "/b2", "/b3"], vec!["/a1", "/a3"]]
    );
    assert_eq!(fewer.groups[1].id, first.groups[0].id);
    engine.retain_folders(|folder| folder.starts_with("/b1"));
    assert_eq!(groups(&engine.snapshot()), [vec!["/b1"]]);
}

#[test]
fn two_groups_that_a_face_brings_together_become_one() {
    // A shot of somebody so unlike three others of them that it is not
    // put with those: 0.43 alike.
    let mut engine = Likeness::default();
    let far = toward(&[(0, 0.45), (100, (1.0f32 - 0.45 * 0.45).sqrt())]);
    add(&mut engine, face("/far", far, None));
    for shot in 1..=3 {
        let photo = format!("/a{shot}");
        add(&mut engine, face(&photo, looks(0, shot, 0.95), None));
    }
    let apart = engine.snapshot();
    assert_eq!(groups(&apart), [vec!["/a1", "/a2", "/a3"], vec!["/far"]]);
    let large = apart.groups[0].id;

    // One between them, 0.89 like the first and 0.71 like the others:
    // it joins the first, and the two of them are like the three.
    let rest = (1.0f32 - 0.75 * 0.75 - 0.62 * 0.62).sqrt();
    let between = toward(&[(0, 0.75), (100, 0.62), (101, rest)]);
    add(&mut engine, face("/mid", between, None));
    let joined = engine.snapshot();
    assert_eq!(groups(&joined), [vec!["/a1", "/a2", "/a3", "/far", "/mid"]]);
    // Under the number of the larger, which is the one being looked at
    // if either is.
    assert_eq!(joined.groups[0].id, large);
}

#[test]
fn a_face_taken_out_of_its_group_stays_out() {
    let mut engine = Likeness::default();
    for shot in 0..4 {
        let photo = format!("/a{shot}");
        add(&mut engine, face(&photo, looks(0, shot, SAME), None));
    }
    let before = engine.snapshot();
    assert_eq!(groups(&before), [vec!["/a0", "/a1", "/a2", "/a3"]]);

    let mut out = face("/a1", looks(0, 1, SAME), None);
    out.apart = true;
    add(&mut engine, out.clone());
    let after = engine.snapshot();
    assert_eq!(groups(&after), [vec!["/a0", "/a2", "/a3"], vec!["/a1"]]);
    assert_eq!(after.groups[0].id, before.groups[0].id);

    // Nothing joins it either, however alike, and being told of it
    // again changes nothing.
    add(&mut engine, face("/a4", looks(0, 1, 0.99), None));
    add(&mut engine, out);
    assert_eq!(
        groups(&engine.snapshot()),
        [vec!["/a0", "/a2", "/a3", "/a4"], vec!["/a1"]]
    );
}

#[test]
fn people_are_suggested_from_their_named_faces() {
    let mut engine = Likeness::default();
    for shot in 0..3 {
        let photo = format!("/maria{shot}");
        add(
            &mut engine,
            face(&photo, looks(0, shot, SAME), Some("Maria")),
        );
        let photo = format!("/pere{shot}");
        add(
            &mut engine,
            face(&photo, looks(1, 10 + shot, SAME), Some("Pere")),
        );
    }
    add(&mut engine, face("/who1", looks(0, 20, SAME), None));
    add(&mut engine, face("/who2", looks(0, 21, SAME), None));
    add(&mut engine, face("/stranger", looks(5, 22, SAME), None));
    let snapshot = engine.snapshot();
    // Named faces are not among those to be named.
    assert_eq!(
        groups(&snapshot),
        [vec!["/who1", "/who2"], vec!["/stranger"]]
    );
    let who = candidates(&snapshot, "/who1");
    assert_eq!(who.len(), 1, "{who:?}");
    assert_eq!(who[0].0, "Maria");
    assert!(near(who[0].1, 0.64), "{who:?}");
    assert_eq!(candidates(&snapshot, "/who2"), who);
    assert_eq!(candidates(&snapshot, "/stranger"), []);
    let asked: Vec<&Path> = snapshot
        .suggested("Maria")
        .iter()
        .map(|(face, _)| &*face.photo)
        .collect();
    assert_eq!(asked, [Path::new("/who1"), Path::new("/who2")]);
    assert_eq!(snapshot.suggested("Pere"), []);
    assert_eq!(snapshot.people().collect::<Vec<_>>(), ["Maria"]);

    // "This is not Maria": never again for that face, which its group
    // does not bring back, and still for the other.
    let mut not_maria = face("/who1", looks(0, 20, SAME), None);
    not_maria.rejected = vec!["Maria".to_owned()];
    add(&mut engine, not_maria);
    let snapshot = engine.snapshot();
    assert_eq!(groups(&snapshot)[0], ["/who1", "/who2"]);
    assert_eq!(candidates(&snapshot, "/who1"), []);
    assert_eq!(candidates(&snapshot, "/who2"), who);
    assert_eq!(snapshot.suggested("Maria").len(), 1);

    // Maria is removed: her faces are faces of nobody, to be grouped
    // with the others like them, and nobody is suggested for any.
    for shot in 0..3 {
        let photo = format!("/maria{shot}");
        add(&mut engine, face(&photo, looks(0, shot, SAME), None));
    }
    let snapshot = engine.snapshot();
    assert_eq!(snapshot.groups[0].faces.len(), 5);
    assert_eq!(snapshot.groups[0].candidates, []);
    assert_eq!(snapshot.people().count(), 0);
}

#[test]
fn naming_faces_makes_them_examples_at_once() {
    let mut engine = Likeness::default();
    // Four faces of somebody nobody has named, in two groups: two taken
    // head on, and two so much from the side that they are only like
    // each other.
    add(&mut engine, face("/front1", looks(0, 0, SAME), None));
    add(&mut engine, face("/front2", looks(0, 1, SAME), None));
    add(&mut engine, face("/side1", looks(7, 2, SAME), None));
    add(&mut engine, face("/side2", looks(7, 3, SAME), None));
    add(&mut engine, face("/side3", looks(7, 4, SAME), None));
    let snapshot = engine.snapshot();
    assert_eq!(snapshot.groups.len(), 2);
    assert!(
        snapshot
            .groups
            .iter()
            .all(|group| group.candidates.is_empty())
    );

    // The first group is named, and one of the second: the rest of the
    // second is asked about at once.
    add(
        &mut engine,
        face("/front1", looks(0, 0, SAME), Some("Anna")),
    );
    add(
        &mut engine,
        face("/front2", looks(0, 1, SAME), Some("Anna")),
    );
    assert_eq!(candidates(&engine.snapshot(), "/side2"), []);
    add(&mut engine, face("/side1", looks(7, 2, SAME), Some("Anna")));
    let snapshot = engine.snapshot();
    assert_eq!(groups(&snapshot), [vec!["/side2", "/side3"]]);
    let asked = candidates(&snapshot, "/side2");
    assert_eq!(asked.len(), 1);
    // As alike as to the one look of hers that they are like, not to
    // all her faces taken together, of which two are nothing like them.
    assert_eq!(asked[0].0, "Anna");
    assert!(near(asked[0].1, 0.64), "{asked:?}");
}

#[test]
fn the_likeliest_person_is_asked_about_first() {
    let mut engine = Likeness::default();
    // Two sisters: a face that is 0.6 like one and 0.45 like the other.
    let sister = |own: f32, shared: f32, shot: usize| {
        let rest = (1.0f32 - shared * shared - own * own).max(0.0).sqrt();
        toward(&[(0, shared), (1, own), (30 + shot, rest)])
    };
    add(
        &mut engine,
        face("/laia", sister(0.75, 0.6, 0), Some("Laia")),
    );
    add(
        &mut engine,
        face("/nuria", sister(-0.2, 0.9, 1), Some("Núria")),
    );
    add(&mut engine, face("/who", sister(0.3, 0.75, 2), None));
    let snapshot = engine.snapshot();
    let asked = candidates(&snapshot, "/who");
    let names: Vec<&str> = asked.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["Laia", "Núria"], "{asked:?}");
    assert!(asked[0].1 > asked[1].1 && asked[1].1 >= 0.4);
    // Only under the likeliest, so that no face is asked about twice.
    assert_eq!(snapshot.suggested("Laia").len(), 1);
    assert_eq!(snapshot.suggested("Núria"), []);

    // Not her: then the other is who is asked about.
    let mut not_laia = face("/who", sister(0.3, 0.75, 2), None);
    not_laia.rejected = vec!["Laia".to_owned()];
    add(&mut engine, not_laia);
    let snapshot = engine.snapshot();
    assert_eq!(snapshot.suggested("Laia"), []);
    assert_eq!(snapshot.suggested("Núria").len(), 1);
    assert_eq!(candidates(&snapshot, "/who")[0].0, "Núria");
}

#[test]
fn the_thresholds_are_the_users() {
    let strict = Thresholds {
        group: 0.70,
        suggest: 0.70,
    };
    let mut engine = Likeness::new(strict);
    add(&mut engine, face("/anna", looks(0, 0, SAME), Some("Anna")));
    // In the order the faces would be told of at the next start, which
    // is not the order of their names.
    for (photo, shot) in [("/b", 1), ("/a", 2), ("/c", 3)] {
        add(&mut engine, face(photo, looks(0, shot, SAME), None));
    }
    let snapshot = engine.snapshot();
    assert_eq!(snapshot.groups.len(), 3);
    assert_eq!(snapshot.suggested("Anna"), []);

    // Asking for less to be suggested needs no new groups.
    engine.set_thresholds(Thresholds {
        group: 0.70,
        suggest: 0.60,
    });
    let snapshot = engine.snapshot();
    assert_eq!(snapshot.groups.len(), 3);
    assert_eq!(snapshot.suggested("Anna").len(), 3);

    // Asking for larger groups makes them again, from the faces in an
    // order of their own.
    engine.set_thresholds(Thresholds {
        group: 0.60,
        suggest: 0.60,
    });
    assert_eq!(engine.thresholds().group, 0.60);
    assert_eq!(groups(&engine.snapshot()), [vec!["/a", "/b", "/c"]]);
}

#[test]
fn many_faces_are_compared_in_reasonable_time() {
    // Not a measurement (see docs/faces.md for those): only that nothing
    // here grows with the square of the faces of a group.
    let mut engine = Likeness::default();
    let started = std::time::Instant::now();
    for n in 0..3000usize {
        let photo = format!("/p{n}");
        let (person, shot) = (n % 25, n % 100);
        let name = (n % 3 == 0).then(|| format!("person {person}"));
        add(
            &mut engine,
            face(&photo, looks(person, shot, SAME), name.as_deref()),
        );
    }
    let snapshot = engine.snapshot();
    assert_eq!(snapshot.groups.len(), 25);
    assert!(
        snapshot
            .groups
            .iter()
            .all(|group| group.candidates.len() == 1)
    );
    assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
}

#[test]
fn the_groups_of_one_run_are_those_of_the_next() {
    let dir = std::env::temp_dir().join(format!("mosaic-likeness-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let file = dir.join("nested/groups.bin");
    let mut engine = Likeness::default();
    add(&mut engine, face("/a1", looks(0, 0, SAME), None));
    add(&mut engine, face("/b1", looks(1, 1, SAME), None));
    add(&mut engine, face("/a2", looks(0, 2, SAME), None));
    let before = engine.snapshot();
    likeness::save_groups(&file, 0.5, &before.groups).unwrap();
    let kept = likeness::load_groups(&file, 0.5);
    assert_eq!(kept, [vec![id("/a1", 0), id("/a2", 0)], vec![id("/b1", 0)]]);

    // Told of the same faces in another order, the groups are the same.
    let mut engine = Likeness::default();
    engine.remember(kept.clone());
    add(&mut engine, face("/a2", looks(0, 2, SAME), None));
    add(&mut engine, face("/b1", looks(1, 1, SAME), None));
    add(&mut engine, face("/a1", looks(0, 0, SAME), None));
    assert_eq!(
        groups(&engine.snapshot()),
        [vec!["/a2", "/a1"], vec!["/b1"]]
    );

    // Nothing is compared for that: faces that look nothing alike are
    // together again if they were, which only shows that it is so. One
    // that was not there before is compared as ever (here it is like
    // one of the two and not the other, so not enough like both), and
    // one that has a name since, or was taken out, is not put back.
    let mut engine = Likeness::default();
    engine.remember(kept.clone());
    add(&mut engine, face("/a1", looks(5, 0, SAME), None));
    add(&mut engine, face("/a2", looks(6, 2, SAME), None));
    add(&mut engine, face("/b1", looks(5, 3, SAME), Some("Berta")));
    add(&mut engine, face("/new", looks(5, 4, SAME), None));
    engine.forget_remembered();
    let snapshot = engine.snapshot();
    assert_eq!(groups(&snapshot), [vec!["/a1", "/a2"], vec!["/new"]]);
    let mut out = face("/a1", looks(0, 0, SAME), None);
    out.apart = true;
    let mut engine = Likeness::default();
    engine.remember(kept);
    add(&mut engine, out);
    add(&mut engine, face("/a2", looks(0, 2, SAME), None));
    assert_eq!(groups(&engine.snapshot()), [vec!["/a1"], vec!["/a2"]]);

    // Kept for another threshold, or damaged, the file says nothing.
    assert_eq!(
        likeness::load_groups(&file, 0.55),
        Vec::<Vec<FaceId>>::new()
    );
    let mut bytes = std::fs::read(&file).unwrap();
    let middle = bytes.len() / 2;
    bytes[middle] ^= 1;
    std::fs::write(&file, &bytes).unwrap();
    assert_eq!(likeness::load_groups(&file, 0.5), Vec::<Vec<FaceId>>::new());
    assert_eq!(
        likeness::load_groups(&dir.join("none.bin"), 0.5),
        Vec::<Vec<FaceId>>::new()
    );
    std::fs::remove_dir_all(&dir).unwrap();
}
