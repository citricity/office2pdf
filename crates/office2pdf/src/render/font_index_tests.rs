use super::*;

/// A directory of this test's own, removed when the test ends.
struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let unique: usize = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "office2pdf-font-index-{label}-{}-{unique}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).expect("the temporary directory is created");
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

fn tracked_font(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fonts")
        .join(name);
    std::fs::read(path).expect("the tracked font should be readable")
}

/// Write `bytes` as a font that was last changed `age_secs` ago, old enough
/// for the index to keep.
fn write_settled_font(path: &Path, bytes: &[u8], age_secs: u64) {
    std::fs::write(path, bytes).expect("the font is written");
    std::fs::File::options()
        .write(true)
        .open(path)
        .and_then(|file| file.set_modified(SystemTime::now() - Duration::from_secs(age_secs)))
        .expect("the font's modified time is set");
}

/// One run of the tool: load the index, scan `fonts`, save.
fn run(index_file: &Path, fonts: &Path) -> (Vec<FoundFace>, usize) {
    let mut index = FontIndex::load(index_file);
    let faces: Vec<FoundFace> = scan(Some(&mut index), |database| database.load_fonts_dir(fonts));
    (faces, index.faces_read)
}

fn families(faces: &[FoundFace]) -> Vec<String> {
    let mut families: Vec<String> = faces.iter().map(|face| face.info.family.clone()).collect();
    families.sort();
    families
}

/// What typst-kit's own scan finds, in its order.
fn typst_kit_faces(
    found: impl Iterator<Item = (typst_kit::fonts::FontPath, FontInfo)>,
) -> Vec<(PathBuf, u32, FontInfo)> {
    found
        .map(|(found, info)| (found.path, found.index, info))
        .collect()
}

fn as_tuples(faces: Vec<FoundFace>) -> Vec<(PathBuf, u32, FontInfo)> {
    faces
        .into_iter()
        .map(|face| (face.path, face.index, face.info))
        .collect()
}

#[test]
fn a_second_run_reads_no_font_and_finds_the_same_faces() {
    let fonts = TempDir::new("fonts");
    let cache = TempDir::new("cache");
    let index_file = cache.path.join("font-index.tsv");
    write_settled_font(
        &fonts.path.join("NotoSerif-Regular.ttf"),
        &tracked_font("NotoSerif-Regular.ttf"),
        3600,
    );
    write_settled_font(
        &fonts.path.join("Selawik-Regular.ttf"),
        &tracked_font("Selawik-Regular.ttf"),
        3600,
    );

    let (first, first_read) = run(&index_file, &fonts.path);
    let (second, second_read) = run(&index_file, &fonts.path);

    assert_eq!(first_read, 2, "the first run reads both fonts");
    assert_eq!(second_read, 0, "the second run reads neither");
    assert_eq!(
        as_tuples(second),
        typst_kit_faces(typst_kit::fonts::scan(&fonts.path)),
        "the indexed scan gives exactly what a plain scan gives"
    );
    assert_eq!(first.len(), 2);
}

#[test]
fn a_scan_without_an_index_gives_what_typst_kit_gives() {
    let fonts = TempDir::new("plain");
    std::fs::write(
        fonts.path.join("NotoSerif-Regular.ttf"),
        tracked_font("NotoSerif-Regular.ttf"),
    )
    .unwrap();
    std::fs::write(fonts.path.join("not-a-font.ttf"), b"not a font").unwrap();

    let ours = scan(None, |database| database.load_fonts_dir(&fonts.path));

    assert_eq!(
        as_tuples(ours),
        typst_kit_faces(typst_kit::fonts::scan(&fonts.path))
    );
}

#[test]
fn the_systems_fonts_are_listed_as_typst_kit_lists_them() {
    let ours = scan(None, load_system_fonts);

    assert_eq!(as_tuples(ours), typst_kit_faces(typst_kit::fonts::system()));
}

#[test]
fn an_added_font_is_found_and_is_the_only_one_read() {
    let fonts = TempDir::new("added");
    let cache = TempDir::new("cache");
    let index_file = cache.path.join("font-index.tsv");
    write_settled_font(
        &fonts.path.join("NotoSerif-Regular.ttf"),
        &tracked_font("NotoSerif-Regular.ttf"),
        3600,
    );
    run(&index_file, &fonts.path);

    write_settled_font(
        &fonts.path.join("Selawik-Regular.ttf"),
        &tracked_font("Selawik-Regular.ttf"),
        1800,
    );
    let (faces, read) = run(&index_file, &fonts.path);

    assert_eq!(families(&faces), ["Noto Serif", "Selawik"]);
    assert_eq!(read, 1, "only the added font is read");
    assert_eq!(run(&index_file, &fonts.path).1, 0, "and it is then kept");
}

#[test]
fn a_replaced_font_is_read_again() {
    let fonts = TempDir::new("replaced");
    let cache = TempDir::new("cache");
    let index_file = cache.path.join("font-index.tsv");
    let font = fonts.path.join("Body.ttf");
    write_settled_font(&font, &tracked_font("NotoSerif-Regular.ttf"), 3600);
    assert_eq!(families(&run(&index_file, &fonts.path).0), ["Noto Serif"]);

    write_settled_font(&font, &tracked_font("Selawik-Regular.ttf"), 1800);
    let (faces, read) = run(&index_file, &fonts.path);

    assert_eq!(families(&faces), ["Selawik"], "the new file's face is used");
    assert_eq!(read, 1);
}

#[test]
fn a_font_replaced_by_one_of_the_same_size_is_read_again() {
    let fonts = TempDir::new("same-size");
    let cache = TempDir::new("cache");
    let index_file = cache.path.join("font-index.tsv");
    let font = fonts.path.join("Body.ttf");
    let bytes: Vec<u8> = tracked_font("NotoSerif-Regular.ttf");
    write_settled_font(&font, &bytes, 3600);
    run(&index_file, &fonts.path);

    write_settled_font(&font, &bytes, 1800);

    assert_eq!(
        run(&index_file, &fonts.path).1,
        1,
        "a different modified time alone means the file changed"
    );
}

#[test]
fn a_removed_font_is_no_longer_found_and_leaves_the_index() {
    let fonts = TempDir::new("removed");
    let cache = TempDir::new("cache");
    let index_file = cache.path.join("font-index.tsv");
    let removed = fonts.path.join("Selawik-Regular.ttf");
    write_settled_font(
        &fonts.path.join("NotoSerif-Regular.ttf"),
        &tracked_font("NotoSerif-Regular.ttf"),
        3600,
    );
    write_settled_font(&removed, &tracked_font("Selawik-Regular.ttf"), 3600);
    run(&index_file, &fonts.path);

    std::fs::remove_file(&removed).unwrap();
    let (faces, read) = run(&index_file, &fonts.path);
    assert_eq!(families(&faces), ["Noto Serif"]);
    assert_eq!(read, 0);

    // Nothing was read, yet the run saved the index without the missing file.
    let saved: String = std::fs::read_to_string(&index_file).unwrap();
    assert!(!saved.contains("Selawik-Regular.ttf"), "{saved}");
    assert!(saved.contains("NotoSerif-Regular.ttf"), "{saved}");
}

#[test]
fn a_changed_font_replaces_the_index_already_saved() {
    let fonts = TempDir::new("resaved");
    let cache = TempDir::new("cache");
    let index_file = cache.path.join("font-index.tsv");
    write_settled_font(
        &fonts.path.join("NotoSerif-Regular.ttf"),
        &tracked_font("NotoSerif-Regular.ttf"),
        3600,
    );
    run(&index_file, &fonts.path);
    let first: String = std::fs::read_to_string(&index_file).unwrap();

    write_settled_font(
        &fonts.path.join("Selawik-Regular.ttf"),
        &tracked_font("Selawik-Regular.ttf"),
        1800,
    );
    run(&index_file, &fonts.path);

    let second: String = std::fs::read_to_string(&index_file).unwrap();
    assert_ne!(first, second, "the save replaced the existing index");
    assert!(second.contains("Selawik-Regular.ttf"), "{second}");
}

#[test]
fn a_damaged_index_is_ignored_and_rewritten() {
    let fonts = TempDir::new("damaged");
    let cache = TempDir::new("cache");
    let index_file = cache.path.join("font-index.tsv");
    write_settled_font(
        &fonts.path.join("NotoSerif-Regular.ttf"),
        &tracked_font("NotoSerif-Regular.ttf"),
        3600,
    );
    run(&index_file, &fonts.path);
    let good: String = std::fs::read_to_string(&index_file).unwrap();

    for damaged in [
        "",
        "not an index\n",
        &good[..good.len() / 2],
        &good.replace("Noto Serif", "Noto \u{0}\"Serif"),
        &format!("{HEADER}\n/a/font.ttf\tten\t1\t0\t-\n"),
    ] {
        std::fs::write(&index_file, damaged).unwrap();
        let (faces, read) = run(&index_file, &fonts.path);
        assert_eq!(families(&faces), ["Noto Serif"], "after: {damaged:?}");
        assert_eq!(read, 1, "the font is read from its file: {damaged:?}");
        assert_eq!(
            run(&index_file, &fonts.path).1,
            0,
            "the index is whole again"
        );
    }
}

#[test]
fn an_index_from_another_version_is_rebuilt() {
    let fonts = TempDir::new("version");
    let cache = TempDir::new("cache");
    let index_file = cache.path.join("font-index.tsv");
    write_settled_font(
        &fonts.path.join("NotoSerif-Regular.ttf"),
        &tracked_font("NotoSerif-Regular.ttf"),
        3600,
    );
    run(&index_file, &fonts.path);
    let saved: String = std::fs::read_to_string(&index_file).unwrap();
    std::fs::write(
        &index_file,
        saved.replacen(HEADER, "office2pdf-font-index\t1\t0.0.1", 1),
    )
    .unwrap();

    assert_eq!(run(&index_file, &fonts.path).1, 1);
    assert!(
        std::fs::read_to_string(&index_file)
            .unwrap()
            .starts_with(HEADER)
    );
}

#[test]
fn an_index_that_cannot_be_written_leaves_the_scan_whole() {
    let fonts = TempDir::new("unwritable");
    let cache = TempDir::new("cache");
    // The index's folder is a file, so it can be neither created nor written.
    let blocker = cache.path.join("blocker");
    std::fs::write(&blocker, b"").unwrap();
    let index_file = blocker.join("font-index.tsv");
    write_settled_font(
        &fonts.path.join("NotoSerif-Regular.ttf"),
        &tracked_font("NotoSerif-Regular.ttf"),
        3600,
    );

    for _ in 0..2 {
        let (faces, read) = run(&index_file, &fonts.path);
        assert_eq!(families(&faces), ["Noto Serif"]);
        assert_eq!(read, 1);
    }
    assert_eq!(std::fs::read_dir(&cache.path).unwrap().count(), 1);
}

#[test]
fn a_font_changed_moments_ago_is_read_every_run_and_never_saved() {
    let fonts = TempDir::new("fresh");
    let cache = TempDir::new("cache");
    let index_file = cache.path.join("font-index.tsv");
    let font = fonts.path.join("NotoSerif-Regular.ttf");
    std::fs::write(&font, tracked_font("NotoSerif-Regular.ttf")).unwrap();
    // However slowly this test runs, the font never looks settled.
    std::fs::File::options()
        .write(true)
        .open(&font)
        .and_then(|file| file.set_modified(SystemTime::now() + Duration::from_secs(3600)))
        .unwrap();

    for _ in 0..2 {
        let (faces, read) = run(&index_file, &fonts.path);
        assert_eq!(families(&faces), ["Noto Serif"]);
        assert_eq!(read, 1);
    }
    assert!(
        !index_file.exists(),
        "nothing settled was read, so nothing is saved"
    );
}

#[test]
fn a_font_that_cannot_be_read_just_now_is_not_remembered_as_unusable() {
    let noto: FontInfo = FontInfo::new(&tracked_font("NotoSerif-Regular.ttf"), 0).unwrap();
    let mut index = FontIndex::load(Path::new("/nonexistent/office2pdf-font-index.tsv"));
    let stamp = Some(FileStamp {
        size: 10,
        modified_secs: 20,
    });
    let path = Path::new("/fonts/busy.ttf");

    assert!(
        index
            .face_info(path, 0, stamp, || Err(Unreadable))
            .is_none()
    );
    assert_eq!(
        index.face_info(path, 0, stamp, || Ok(Some(noto.clone()))),
        Some(noto),
        "the next attempt reads the file again"
    );
}

#[test]
fn runs_saving_at_once_never_leave_a_partial_index() {
    let fonts = TempDir::new("concurrent");
    let cache = TempDir::new("cache");
    let index_file = cache.path.join("font-index.tsv");
    for (name, source) in [
        ("a.ttf", "NotoSerif-Regular.ttf"),
        ("b.ttf", "Selawik-Regular.ttf"),
        ("c.ttf", "Selawik-Bold.ttf"),
    ] {
        write_settled_font(&fonts.path.join(name), &tracked_font(source), 3600);
    }

    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                for _ in 0..10 {
                    // Each run starts from nothing, so each one saves.
                    let mut index = FontIndex::load(&cache.path.join("absent.tsv"));
                    index.location = index_file.clone();
                    let faces = scan(Some(&mut index), |database| {
                        database.load_fonts_dir(&fonts.path)
                    });
                    assert_eq!(faces.len(), 3);
                    if let Ok(saved) = std::fs::read_to_string(&index_file) {
                        let files = parse(&saved).expect("a saved index is always whole");
                        assert_eq!(files.len(), 3);
                    }
                }
            });
        }
    });

    assert_eq!(run(&index_file, &fonts.path).1, 0);
    let leftovers: Vec<_> = std::fs::read_dir(&cache.path)
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name())
        .collect();
    assert_eq!(leftovers, ["font-index.tsv"], "no temporary file is left");
}

#[test]
fn a_face_typst_cannot_use_is_not_read_again() {
    let mut index = FontIndex::load(Path::new("/nonexistent/office2pdf-font-index.tsv"));
    let stamp = Some(FileStamp {
        size: 10,
        modified_secs: 20,
    });
    let path = Path::new("/fonts/odd.ttf");

    assert!(index.face_info(path, 0, stamp, || Ok(None)).is_none());
    assert!(
        index
            .face_info(path, 0, stamp, || panic!("the face is already known"))
            .is_none()
    );
}

#[test]
fn every_face_of_a_collection_is_kept_under_its_own_index() {
    let noto: FontInfo = FontInfo::new(&tracked_font("NotoSerif-Regular.ttf"), 0).unwrap();
    let selawik: FontInfo = FontInfo::new(&tracked_font("Selawik-Regular.ttf"), 0).unwrap();
    let cache = TempDir::new("collection");
    let index_file = cache.path.join("font-index.tsv");
    let stamp = Some(FileStamp {
        size: 10,
        modified_secs: 20,
    });
    // The collection must exist to survive the save's check for removed files.
    let collection = cache.path.join("pair.ttc");
    std::fs::write(&collection, b"").unwrap();

    let mut index = FontIndex::load(&index_file);
    index.face_info(&collection, 0, stamp, || Ok(Some(noto.clone())));
    index.face_info(&collection, 1, stamp, || Ok(Some(selawik.clone())));
    index.save_if_changed();

    let mut reloaded = FontIndex::load(&index_file);
    let unread = || -> Result<Option<FontInfo>, Unreadable> { panic!("both faces were saved") };
    assert_eq!(
        reloaded.face_info(&collection, 1, stamp, unread),
        Some(selawik)
    );
    assert_eq!(
        reloaded.face_info(&collection, 0, stamp, unread),
        Some(noto)
    );
}
