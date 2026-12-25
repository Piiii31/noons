//! What a window looks like, for a model that sees: only the part it may see, no larger than it
//! needs, and with the boxes blacked out that only the person types in.

use std::fs::File;
use std::path::Path;

use flow_hands::mapping::Mapping;

/// The longest side a model is given, in pixels.
const LONGEST: usize = 1_280;
/// No more pixels than this differ when only the line blinks that shows where one types.
pub(super) const BLINKS: usize = 100;

/// What a window looks like, as the system tells it.
pub struct Shot {
    /// Red, green, blue and one byte more for each pixel, from the top left.
    pub pixels: Vec<u8>,
    /// How many there are, across and down.
    pub size: (usize, usize),
    /// Where on the screen that is: left, top, right and bottom.
    pub area: [i32; 4],
    /// The app can be told of a click at a place in it.
    pub clicks: bool,
}

impl Shot {
    /// From a file, which is what a Mac gives.
    #[cfg(any(target_os = "macos", test))]
    pub fn read(file: &Path, area: [i32; 4]) -> Option<Self> {
        let file = std::io::BufReader::new(File::open(file).ok()?);
        let mut file = png::Decoder::new(file);
        let whole = png::Transformations::normalize_to_color8() | png::Transformations::ALPHA;
        file.set_transformations(whole);
        let mut file = file.read_info().ok()?;
        let mut pixels = vec![0; file.output_buffer_size()?];
        let told = file.next_frame(&mut pixels).ok()?;
        (told.color_type == png::ColorType::Rgba).then_some(Shot {
            pixels,
            size: (told.width as usize, told.height as usize),
            area,
            clicks: false,
        })
    }

    /// The pixels that show a part of the screen: left, top, right and bottom.
    fn pixels_of(&self, part: [i32; 4]) -> [usize; 4] {
        std::array::from_fn(|side| {
            let along = side % 2;
            let (from, to) = (
                self.area[along],
                self.area[along + 2].max(self.area[along] + 1),
            );
            let far = f64::from(part[side].clamp(from, to) - from) / f64::from(to - from);
            let all = [self.size.0, self.size.1][along];
            (far * all as f64).round() as usize
        })
    }

    /// The dots of a part of the screen, one row after the other.
    pub fn part(&self, part: [i32; 4]) -> Vec<[u8; 4]> {
        let [left, top, right, bottom] = self.pixels_of(part);
        let all = self.pixels.as_chunks::<4>().0;
        let row = |y: usize| all[y * self.size.0..][left..right].iter().copied();
        (top..bottom).flat_map(row).collect()
    }

    /// Where on the screen these pixels are.
    pub(super) fn area_of(&self, pixels: [usize; 4]) -> [i32; 4] {
        std::array::from_fn(|side| {
            let along = side % 2;
            let (from, to) = (self.area[along], self.area[along + 2]);
            let all = [self.size.0, self.size.1][along].max(1);
            let far = pixels[side] as f64 / all as f64;
            from + (far * f64::from(to - from)).round() as i32
        })
    }
}

/// The same as a model is given it.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Picture {
    /// Red, green and blue.
    pixels: Vec<u8>,
    pub size: (usize, usize),
    area: [i32; 4],
    pub clicks: bool,
}

impl Picture {
    /// The part of a shot that shows this place, with these ones blacked out. None when nothing
    /// can be seen in it: some windows keep themselves out of pictures.
    pub fn of(mut shot: Shot, part: [i32; 4], hide: &[[i32; 4]]) -> Option<Self> {
        let all = shot.size.0;
        for one in hide {
            let [left, top, right, bottom] = shot.pixels_of(*one);
            for row in top..bottom {
                shot.pixels[4 * (row * all + left)..4 * (row * all + right)].fill(0);
            }
        }
        let seen = shot.pixels_of(part);
        let [left, top, right, bottom] = seen;
        let (wide, high) = (right - left, bottom - top);
        let longest = wide.max(high).max(1);
        let small = |side: usize| match longest > LONGEST && side > 0 {
            true => (side * LONGEST / longest).max(1),
            false => side,
        };
        let size = (small(wide), small(high));
        let mut pixels = Vec::with_capacity(3 * size.0 * size.1);
        for y in 0..size.1 {
            let rows = top + y * high / size.1..top + (y + 1) * high / size.1;
            for x in 0..size.0 {
                let columns = left + x * wide / size.0..left + (x + 1) * wide / size.0;
                // Each one is what all those are on average that it stands for.
                let mut sum = [0; 3];
                for row in rows.clone() {
                    for column in columns.clone() {
                        let from = 4 * (row * all + column);
                        for (sum, one) in sum.iter_mut().zip(&shot.pixels[from..]) {
                            *sum += usize::from(*one);
                        }
                    }
                }
                let count = rows.len() * columns.len();
                pixels.extend(sum.map(|sum| (sum / count) as u8));
            }
        }
        let (each, _) = pixels.as_chunks::<3>();
        if each.iter().all(|one| *one == each[0]) {
            return None;
        }
        Some(Picture {
            pixels,
            size,
            area: shot.area_of(seen),
            clicks: shot.clicks,
        })
    }

    /// Keeps it as a file.
    pub fn save(&self, to: &Path) -> Result<(), png::EncodingError> {
        let (wide, high) = self.size;
        let mut file = png::Encoder::new(File::create(to)?, wide as u32, high as u32);
        file.set_color(png::ColorType::Rgb);
        file.set_depth(png::BitDepth::Eight);
        file.set_compression(png::Compression::Fast);
        let mut file = file.write_header()?;
        file.write_image_data(&self.pixels)?;
        file.finish()
    }

    /// Whether it shows something else than before, more than a blinking line.
    // shortcut: something that moves by itself in a window always counts as a change, look at what
    // was used there when that keeps a job from ending.
    pub fn differs(&self, before: &Self) -> bool {
        let [now, then] = [self, before].map(|one| one.pixels.as_chunks::<3>().0);
        let pairs = now.iter().zip(then);
        self.size != before.size || pairs.filter(|(now, then)| now != then).count() > BLINKS
    }

    /// Where the places in it are on the screen. Some models give them on a grid instead of in
    /// pixels.
    pub fn places(&self, grid: bool) -> Mapping {
        let size = match grid {
            // Both 0 and 1000 are on it.
            true => (1_001, 1_001),
            false => (self.size.0 as i64, self.size.1 as i64),
        };
        let [left, top, right, bottom] = self.area.map(f64::from);
        Mapping::new(size, (left, top), (right - left, bottom - top))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A window at 100, 50 on the screen, of which each pixel shows two points of it. Red grows to
    /// the right and green downwards.
    fn shot(wide: usize, high: usize) -> Shot {
        let pixel = |x: usize, y: usize| [(x % 256) as u8, (y % 256) as u8, 7, 255];
        let row = |y| (0..wide).flat_map(move |x| pixel(x, y));
        Shot {
            pixels: (0..high).flat_map(row).collect(),
            size: (wide, high),
            area: [100, 50, 100 + 2 * wide as i32, 50 + 2 * high as i32],
            clicks: true,
        }
    }

    fn at(picture: &Picture, x: usize, y: usize) -> [u8; 3] {
        let from = 3 * (y * picture.size.0 + x);
        picture.pixels[from..from + 3].try_into().unwrap()
    }

    #[test]
    fn only_the_part_that_may_be_seen_is_in_a_picture() {
        let all = Picture::of(shot(20, 10), [100, 50, 140, 70], &[]).unwrap();
        assert_eq!((all.size, at(&all, 19, 9)), ((20, 10), [19, 9, 7]));

        // Such as the page in a browser. What lies outside of the window is not in it.
        let part = Picture::of(shot(20, 10), [110, 54, 900, 900], &[[120, 60, 124, 62]]).unwrap();
        assert_eq!((part.size, at(&part, 0, 0)), ((15, 8), [5, 2, 7]));
        // Black is what only the person types in.
        assert_eq!(at(&part, 5, 3), [0; 3]);
        assert_eq!(at(&part, 6, 3), [0; 3]);
        assert_eq!(at(&part, 7, 3), [12, 5, 7]);
        assert_eq!(at(&part, 5, 4), [10, 6, 7]);

        assert!(Picture::of(shot(20, 10), [500, 500, 900, 900], &[]).is_none());
        let mut nothing = shot(20, 10);
        nothing.pixels.fill(0);
        assert!(Picture::of(nothing, [100, 50, 140, 70], &[]).is_none());
    }

    #[test]
    fn a_large_window_is_made_smaller_and_its_places_are_found_again() {
        let picture = Picture::of(shot(2_560, 100), [100, 50, 5_220, 250], &[]).unwrap();
        assert_eq!(picture.size, (1_280, 50));
        // Each pixel is what two times two were on average.
        assert_eq!(at(&picture, 5, 3), [10, 6, 7]);

        // The middle of a pixel, on the screen and back.
        let places = picture.places(false);
        assert_eq!(places.to_global(320.0, 25.0), (1_382.0, 152.0));
        assert_eq!(places.to_shot(1_382.0, 152.0), Some((320, 25)));
        // On the grid the middle is 500, however large the picture is.
        let (x, y) = picture.places(true).to_global(500.0, 500.0);
        assert_eq!((x, y), (2_660.0, 150.0));
    }

    #[test]
    fn a_blinking_line_is_no_change() {
        let whole = [100, 50, 900, 450];
        let before = Picture::of(shot(400, 200), whole, &[]).unwrap();
        let with = |black: [i32; 4]| Picture::of(shot(400, 200), whole, &[black]).unwrap();
        assert!(!before.differs(&before));
        assert!(!with([300, 100, 304, 140]).differs(&before));
        assert!(with([300, 100, 330, 130]).differs(&before));
        let smaller = Picture::of(shot(400, 200), [100, 50, 700, 450], &[]).unwrap();
        assert!(smaller.differs(&before));
    }

    #[test]
    fn a_picture_is_a_file_that_others_can_read() {
        let picture = Picture::of(shot(20, 10), [100, 50, 140, 70], &[]).unwrap();
        let file = tempfile::NamedTempFile::new().unwrap();
        picture.save(file.path()).unwrap();
        let read = Shot::read(file.path(), [100, 50, 140, 70]).unwrap();
        assert_eq!((read.size, read.clicks), ((20, 10), false));
        let again = Picture::of(read, [100, 50, 140, 70], &[]).unwrap();
        assert_eq!(again.pixels, picture.pixels);
    }
}
