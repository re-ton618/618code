use std::io::Cursor;

use image::{Rgb, RgbImage, Rgba, RgbaImage};

use super::small::small;
use super::*;
use crate::testing::Folder;

/// A picture nothing can press much, or one that is almost nothing.
fn noise(width: u32, height: u32) -> RgbImage {
    let mut seed = 1u32;
    RgbImage::from_fn(width, height, |_, _| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let [red, green, blue, _] = (seed >> 3).to_le_bytes();
        Rgb([red, green, blue])
    })
}

fn found(at: &Path, folder: &Path) -> Result<Found, String> {
    take(at.to_str().unwrap(), Some(folder), None)
}

#[test]
fn an_address_is_a_path_of_this_computer_or_the_picture_itself() {
    for address in [
        "/tmp/a.png",
        "a.png",
        "./out/a.png",
        "~/a.png",
        "file:///tmp/a.png",
        "FILE:/tmp/a.png",
        "data:image/png;base64,AAAA",
        "/tmp/shot 12:30.png",
        "12:30.png",
        // Told on a phone, too, of a computer with Windows.
        "C:/shots/a.png",
        "file:///C:/shots/a.png",
    ] {
        assert!(is_address(address), "{address}");
    }
    for address in [
        "",
        "https://a.b/c.png",
        "//a.b/c.png",
        "ftp://a.b/c.png",
        "cid:part",
        "javascript:alert(1)",
    ] {
        assert!(!is_address(address), "{address}");
    }
}

#[test]
fn an_address_is_looked_for_where_it_says() {
    let places = |address| {
        let places = places(
            address,
            Some(Path::new("/work")),
            Some(Path::new("/home/me")),
        );
        let places = places
            .iter()
            .map(|at| at.to_str().unwrap().replace('\\', "/"));
        places.collect::<Vec<_>>()
    };
    for (address, expected) in [
        ("/tmp/a.png", &["/tmp/a.png"][..]),
        ("out/a.png", &["/work/out/a.png"]),
        ("~/a.png", &["/home/me/a.png"]),
        // In a path it may be meant either way, and in an address in one.
        ("/a%20b.png", &["/a%20b.png", "/a b.png"]),
        ("file:///a%20%C3%BC.png", &["/a \u{fc}.png"]),
        ("file://localhost/a.png", &["/a.png"]),
        ("/100%.png", &["/100%.png"]),
        ("/a%ff.png", &["/a%ff.png"]),
        // Another computer's.
        ("file://tmp/a.png", &[]),
    ] {
        assert_eq!(places(address), expected, "{address}");
    }
    #[cfg(windows)]
    for (address, expected) in [
        ("C:/shots/a.png", &["C:/shots/a.png"][..]),
        ("C:\\shots\\a.png", &["C:/shots/a.png"]),
        ("file:///C:/my%20shots/a.png", &["C:/my shots/a.png"]),
    ] {
        assert_eq!(places(address), expected, "{address}");
    }
}

#[test]
fn a_picture_is_one_by_what_is_in_it_whatever_it_is_called() {
    let folder = Folder::new(
        "pictures-kinds",
        &[
            ("text.png", "This is no picture."),
            ("empty.png", ""),
            ("cut.png", "\u{89}PNG"),
            ("in/a", ""),
        ],
    );
    let picture = noise(6, 4);
    for (name, format) in [
        ("a.png", ImageFormat::Png),
        ("a.jpg", ImageFormat::Jpeg),
        ("a.webp", ImageFormat::WebP),
        ("a.gif", ImageFormat::Gif),
        ("no name", ImageFormat::Png),
        ("a.txt", ImageFormat::Jpeg),
    ] {
        let at = folder.join(name);
        picture.save_with_format(&at, format).unwrap();
        let is = Found {
            file: at.clone(),
            width: 6,
            height: 4,
        };
        assert_eq!(found(&at, &folder), Ok(is.clone()), "{name}");
        assert_eq!(found(Path::new(name), &folder), Ok(is), "{name}");
    }
    for (name, why) in [
        ("text.png", NO_PICTURE),
        ("empty.png", NO_PICTURE),
        ("cut.png", NO_PICTURE),
        ("in", NO_PICTURE),
        ("gone.png", NOT_THERE),
    ] {
        assert_eq!(found(Path::new(name), &folder), Err(why.into()), "{name}");
    }
    // Its head tells its size, and nothing more of it is needed.
    let whole = fs::read(folder.join("a.png")).unwrap();
    fs::write(folder.join("half.png"), &whole[..whole.len() - 16]).unwrap();
    assert!(found(Path::new("half.png"), &folder).is_ok());
}

#[cfg(unix)]
#[test]
fn what_is_no_file_is_refused_and_not_waited_for() {
    let folder = Folder::new("pictures-pipe", &[("a", "")]);
    let _gate = folder.gate_at("pipe.png");
    assert_eq!(
        found(Path::new("pipe.png"), &folder),
        Err(NO_PICTURE.into())
    );
    assert!(small(&folder.join("pipe.png"), 100, 1_000).is_err());
    assert_eq!(
        found(Path::new("/dev/zero"), &folder),
        Err(NO_PICTURE.into())
    );
}

#[test]
fn one_that_is_too_large_is_not_read() {
    let folder = Folder::new("pictures-large", &[("a", "")]);
    let at = folder.join("wide.png");
    noise(2, 2).save(&at).unwrap();
    // 10,000 by 6,001, by its head.
    let mut bytes = fs::read(&at).unwrap();
    let mut says = |height: u32| {
        bytes[16..20].copy_from_slice(&10_000u32.to_be_bytes());
        bytes[20..24].copy_from_slice(&height.to_be_bytes());
        let sum = sum_of(&bytes[12..29]);
        bytes[29..33].copy_from_slice(&sum.to_be_bytes());
        fs::write(&at, &bytes).unwrap();
        found(&at, &folder).map(|of| of.height)
    };
    assert_eq!(says(6_000), Ok(6_000));
    assert_eq!(says(6_001), Err(TOO_LARGE.into()));

    let long = File::options().write(true).open(&at).unwrap();
    long.set_len(MOST_BYTES + 1).unwrap();
    assert_eq!(found(&at, &folder), Err(TOO_LARGE.into()));
}

/// What a part of a PNG ends with (its CRC).
fn sum_of(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(u32::MAX, |sum, byte| {
        (0..8).fold(sum ^ u32::from(*byte), |sum, _| {
            (sum >> 1) ^ (0xedb8_8320 * (sum & 1))
        })
    })
}

#[test]
fn a_picture_that_is_in_the_text_is_put_in_a_file() {
    let folder = Folder::new("pictures-data", &[("a", "")]);
    let keeps = folder.join("kept");
    let mut bytes = Vec::new();
    let picture = noise(5, 3);
    picture
        .write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)
        .unwrap();
    // The kind it is said to be is no matter.
    let address = format!("data:image/jpeg;base64,{}", BASE64_STANDARD.encode(&bytes));
    let found = take(&address, None, Some(&keeps)).unwrap();
    assert_eq!((found.width, found.height), (5, 3));
    assert!(found.file.starts_with(&keeps) && is_called_one(found.file.to_str().unwrap()));
    assert_eq!(fs::read(&found.file).unwrap(), bytes);
    assert_eq!(take(&address, None, Some(&keeps)), Ok(found));
    assert_eq!(fs::read_dir(&keeps).unwrap().count(), 1);
    for address in [
        "data:text/html;base64,AAAA",
        "data:image/png,AAAA",
        "data:image/png;base64,AAAA",
        "data:image/png;base64,\u{fc}",
    ] {
        assert!(take(address, None, Some(&keeps)).is_err(), "{address}");
    }
}

#[test]
fn what_was_taken_stays_whatever_becomes_of_the_file() {
    let folder = Folder::new("pictures-taken", &[("a", "")]);
    let (at, keeps) = (folder.join("a.png"), folder.join("kept/one"));
    let takes = |width| {
        noise(width, 4).save(&at).unwrap();
        take(at.to_str().unwrap(), None, Some(&keeps)).unwrap()
    };
    assert_eq!(kept(&keeps), None);
    let first = takes(6);
    assert_eq!((first.width, kept(&keeps)), (6, Some(first.clone())));
    assert_eq!(takes(6), first);
    // Another picture has another name, and is the only one.
    let next = takes(8);
    assert_ne!(next.file, first.file);
    assert_eq!(fs::read_dir(&keeps).unwrap().count(), 1);
    fs::write(&at, "no picture").unwrap();
    assert!(take(at.to_str().unwrap(), None, Some(&keeps)).is_err());
    fs::remove_file(&at).unwrap();
    assert!(take(at.to_str().unwrap(), None, Some(&keeps)).is_err());
    assert_eq!(kept(&keeps), Some(next));
    assert_eq!(named(at.to_str().unwrap(), None), Some(at));
}

#[test]
fn copies_go_that_are_old_or_too_much() {
    let all = Folder::new("pictures-tidied", &[("of-before.png", "1234")]);
    let now = SystemTime::now();
    let day = Duration::from_hours(24);
    let puts = |name: &str, age: u32| {
        let folder = all.join(name);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("a.png"), "1234").unwrap();
        let file = File::options().write(true).open(folder.join("a.png"));
        file.unwrap().set_modified(now - day * age).unwrap();
    };
    for (name, age) in [("new", 0), ("week", 7), ("weeks", 20), ("old", 31)] {
        puts(name, age);
    }
    let left = || {
        let names = ["new", "week", "weeks", "old"];
        let is_there = |name: &&str| all.join(name).join("a.png").exists();
        names.into_iter().filter(is_there).collect::<Vec<_>>()
    };
    tidy_to(&all, now, 100);
    assert_eq!(left(), ["new", "week", "weeks"]);
    assert!(!all.join("of-before.png").exists());
    tidy_to(&all, now, 8);
    assert_eq!(left(), ["new", "week"]);
    // With nothing left in it a folder goes too.
    assert!(!all.join("old").exists());
}

#[test]
fn only_what_is_called_a_picture_is_opened_by_the_system() {
    for name in ["/a.png", "/a.JPG", "/a.jpeg", "/a.webp", "/a.b.gif"] {
        assert!(is_called_one(name), "{name}");
    }
    for name in ["/a", "/a.html", "/a.png.desktop", "/a.svg", "/.png"] {
        assert!(!is_called_one(name), "{name}");
    }
}

#[test]
fn a_picture_that_fits_is_given_as_it_is() {
    let folder = Folder::new("small-fits", &[("a", "")]);
    for name in ["a.png", "a.gif"] {
        let at = folder.join(name);
        noise(40, 20).save(&at).unwrap();
        let bytes = fs::read(&at).unwrap();
        assert_eq!(small(&at, 40, bytes.len()), Ok(bytes));
    }
}

#[test]
fn a_large_picture_is_made_as_small_as_it_has_to_be() {
    let folder = Folder::new("small-large", &[("a", "")]);
    let at = folder.join("a.png");
    noise(1_200, 600).save(&at).unwrap();
    assert!(fs::metadata(&at).unwrap().len() > 2_000_000);
    for (most_px, most_bytes) in [(800, 10_000_000), (800, 60_000), (5_000, 200_000)] {
        let small = small(&at, most_px, most_bytes).unwrap();
        assert!(small.len() <= most_bytes);
        assert_eq!(format(&small), Some(ImageFormat::Jpeg));
        let read = image::load_from_memory(&small).unwrap();
        let (width, height) = (read.width(), read.height());
        assert!(width <= most_px && width > 100);
        // Within the pixel that is lost to a half.
        assert!(width.abs_diff(height * 2) <= 1, "{width} x {height}");
    }
    assert!(small(&at, 800, 10).is_err());

    // Large areas of one color are less as a PNG.
    RgbImage::from_pixel(1_200, 600, Rgb([9, 9, 9]))
        .save(&at)
        .unwrap();
    let small = small(&at, 300, 60_000).unwrap();
    assert_eq!(format(&small), Some(ImageFormat::Png));
}

#[test]
fn what_shows_through_a_picture_goes_on_doing_so_while_there_is_room() {
    let folder = Folder::new("small-through", &[("a", "")]);
    let at = folder.join("a.png");
    let opaque = noise(400, 400);
    let picture = RgbaImage::from_fn(400, 400, |x, y| {
        let [red, green, blue] = opaque.get_pixel(x, y).0;
        Rgba([red, green, blue, if x < 200 { 0 } else { 255 }])
    });
    picture.save(&at).unwrap();
    let through = small(&at, 200, 1_000_000).unwrap();
    let read = image::load_from_memory(&through).unwrap().into_rgba8();
    assert_eq!(read.get_pixel(10, 10).0[3], 0);
    // Without room for that it is on white, not on the colors nobody saw.
    let flat = small(&at, 200, 30_000).unwrap();
    assert_eq!(format(&flat), Some(ImageFormat::Jpeg));
    let read = image::load_from_memory(&flat).unwrap().into_rgb8();
    assert_eq!(read.width(), 200);
    assert!(read.get_pixel(10, 10).0.iter().all(|&color| color > 245));
}

#[test]
fn a_photo_is_turned_as_the_camera_was_held() {
    let folder = Folder::new("small-turned", &[("a", "")]);
    let at = folder.join("a.jpg");
    noise(60, 40).save(&at).unwrap();
    // Exif with nothing but its orientation: a quarter to the right.
    let exif = b"Exif\0\0MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0";
    let mut bytes = fs::read(&at).unwrap();
    let head = [&[0xff, 0xe1, 0, exif.len() as u8 + 2][..], exif].concat();
    bytes.splice(2..2, head);
    fs::write(&at, bytes).unwrap();
    // Though it would fit.
    let small = image::load_from_memory(&small(&at, 100, 1_000_000).unwrap()).unwrap();
    assert_eq!((small.width(), small.height()), (40, 60));
}
