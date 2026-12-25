use std::error::Error;
use std::path::Path;

use ocr::PageImage;

/// Opens an 8-bit or smaller PNG file.
pub fn open(path: &Path) -> Result<PageImage, Box<dyn Error>> {
    let mut decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path)?));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info()?;
    let mut data = vec![
        0;
        reader
            .output_buffer_size()
            .ok_or("the image is too large")?
    ];
    let info = reader.next_frame(&mut data)?;
    let samples = info.color_type.samples();
    let rgba = data[..info.buffer_size()]
        .chunks_exact(samples)
        .flat_map(|pixel| match *pixel {
            [gray] => [gray, gray, gray, 255],
            [gray, alpha] => [gray, gray, gray, alpha],
            [r, g, b] => [r, g, b, 255],
            [r, g, b, alpha] => [r, g, b, alpha],
            _ => unreachable!("a PNG pixel has one to four samples"),
        })
        .collect();
    Ok(PageImage {
        width: info.width,
        height: info.height,
        rgba,
    })
}
