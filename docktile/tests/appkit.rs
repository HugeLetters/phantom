//! The tile's view, drawn as the Dock draws it: on the main thread, which this `main` is.
#[cfg(target_os = "macos")]
fn main() {
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSWorkspace;
    use objc2_foundation::{NSSize, NSString};

    let mtm = MainThreadMarker::new().expect("a test's main runs on the main thread");
    // An app's own icon comes at 32 points: the tile is 128.
    let icon = NSWorkspace::sharedWorkspace().iconForFile(&NSString::from_str("/System/Applications/Calculator.app"));
    assert_eq!(icon.size().width, 32.0);
    let view = docktile::platform::tile_view(mtm, &icon, NSSize::new(128.0, 128.0));
    let rep = view.bitmapImageRepForCachingDisplayInRect(view.bounds()).expect("a bitmap for the view");
    view.cacheDisplayInRect_toBitmapImageRep(view.bounds(), &rep);
    let (width, height, row, pixel) =
        (rep.pixelsWide() as usize, rep.pixelsHigh() as usize, rep.bytesPerRow() as usize, rep.bitsPerPixel() as usize / 8);
    // SAFETY: the bitmap holds `height` rows of `row` bytes.
    let bytes = unsafe { std::slice::from_raw_parts(rep.bitmapData(), row * height) };
    let drawn = (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .filter(|&(x, y)| bytes[y * row + x * pixel..][..pixel].iter().any(|&b| b != 0))
        .count();
    // A filled tile's icon covers over half of it; left at 32 points, a sixteenth at most.
    assert!(drawn * 2 > width * height, "the icon covers {drawn} of {} pixels", width * height);
    println!("test the_apps_own_icon_fills_the_tile ... ok");
}

#[cfg(not(target_os = "macos"))]
fn main() {}
