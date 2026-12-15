//! アイコンの絵（虫めがね）を描く。OS にも他のクレートにも依存しない。
//!
//! トレイのアイコン（実行時に `sys::icon` で HICON にする）と、exe 自体のアイコン
//! （build.rs が `ico_file` で .ico を作る）の両方がこの関数を使う。

/// 色（不透明）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

/// 監視中
pub const NORMAL: Rgb = Rgb(0x25, 0x63, 0xEB);
/// 前回のシャットダウンに問題があった
pub const ATTENTION: Rgb = Rgb(0xEA, 0x58, 0x0C);
/// 一時停止中
pub const PAUSED: Rgb = Rgb(0x6B, 0x72, 0x80);

/// 1 辺あたりの細分（なめらかにするための副標本の数）
const SUB: u32 = 4;

fn dist_to_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let (dx, dy) = (bx - ax, by - ay);
    let t = (((px - ax) * dx + (py - ay) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    let (cx, cy) = (ax + t * dx, ay + t * dy);
    ((px - cx).powi(2) + (py - cy).powi(2)).sqrt()
}

/// `size` × `size` の絵を、上の行から順に 0xAARRGGBB（アルファは乗算していない）で返す。
pub fn render(size: u32, color: Rgb) -> Vec<u32> {
    let s = size as f32;
    // 虫めがねの形（1 辺を 1 とした座標）
    let (cx, cy) = (0.41, 0.41);
    let (r_out, r_in) = (0.34, 0.215);
    let (hx0, hy0, hx1, hy1, hw) = (0.63, 0.63, 0.90, 0.90, 0.10);

    let mut out = Vec::with_capacity((size * size) as usize);
    for y in 0..size {
        for x in 0..size {
            let (mut ring, mut lens) = (0u32, 0u32);
            for sy in 0..SUB {
                for sx in 0..SUB {
                    let px = (x as f32 + (sx as f32 + 0.5) / SUB as f32) / s;
                    let py = (y as f32 + (sy as f32 + 0.5) / SUB as f32) / s;
                    let d = ((px - cx).powi(2) + (py - cy).powi(2)).sqrt();
                    let handle = dist_to_segment(px, py, hx0, hy0, hx1, hy1) <= hw;
                    if (d <= r_out && d >= r_in) || (handle && d >= r_in) {
                        ring += 1;
                    } else if d < r_in {
                        lens += 1;
                    }
                }
            }
            let total = SUB * SUB;
            // 枠は指定の色、レンズの中は半透明の白（暗いタスクバーでも形が分かるように）
            let ring_a = ring as f32 / total as f32;
            let lens_a = lens as f32 / total as f32 * 0.55;
            let a = ring_a + lens_a;
            let pixel = if a <= 0.0 {
                0
            } else {
                let mix = |c: u8| ((c as f32 * ring_a + 255.0 * lens_a) / a).round() as u32;
                let alpha = (a.min(1.0) * 255.0).round() as u32;
                (alpha << 24) | (mix(color.0) << 16) | (mix(color.1) << 8) | mix(color.2)
            };
            out.push(pixel);
        }
    }
    out
}

/// .ico ファイルの中身を作る（各サイズを 32 ビットの BMP で入れる）。
pub fn ico_file(sizes: &[u32], color: Rgb) -> Vec<u8> {
    let mut images: Vec<Vec<u8>> = Vec::new();
    for &size in sizes {
        let pixels = render(size, color);
        let mask_row = size.div_ceil(32) * 4;
        let mut img = Vec::new();
        // BITMAPINFOHEADER（高さは色と透明マスクの 2 枚分）
        img.extend_from_slice(&40u32.to_le_bytes());
        img.extend_from_slice(&(size as i32).to_le_bytes());
        img.extend_from_slice(&((size * 2) as i32).to_le_bytes());
        img.extend_from_slice(&1u16.to_le_bytes());
        img.extend_from_slice(&32u16.to_le_bytes());
        img.extend_from_slice(&0u32.to_le_bytes());
        img.extend_from_slice(&(size * size * 4 + mask_row * size).to_le_bytes());
        img.extend_from_slice(&[0u8; 16]);
        // 色（下の行から、BGRA）
        for y in (0..size).rev() {
            for x in 0..size {
                img.extend_from_slice(&pixels[(y * size + x) as usize].to_le_bytes());
            }
        }
        // 透明マスク（アルファを使うので全部 0）
        img.extend(std::iter::repeat_n(0u8, (mask_row * size) as usize));
        images.push(img);
    }

    let mut ico = Vec::new();
    ico.extend_from_slice(&0u16.to_le_bytes());
    ico.extend_from_slice(&1u16.to_le_bytes());
    ico.extend_from_slice(&(sizes.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (&size, img) in sizes.iter().zip(&images) {
        let dim = if size >= 256 { 0 } else { size as u8 };
        ico.extend_from_slice(&[dim, dim, 0, 0]);
        ico.extend_from_slice(&1u16.to_le_bytes());
        ico.extend_from_slice(&32u16.to_le_bytes());
        ico.extend_from_slice(&(img.len() as u32).to_le_bytes());
        ico.extend_from_slice(&offset.to_le_bytes());
        offset += img.len() as u32;
    }
    for img in images {
        ico.extend_from_slice(&img);
    }
    ico
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alpha(p: u32) -> u32 {
        p >> 24
    }

    #[test]
    fn shape_has_ring_lens_handle_and_empty_corners() {
        let size = 32;
        let px = render(size, NORMAL);
        assert_eq!(px.len(), 32 * 32);
        let at = |x: u32, y: u32| px[(y * size + x) as usize];
        // 四隅のうち左下・右上は透明
        assert_eq!(alpha(at(0, 31)), 0);
        assert_eq!(alpha(at(31, 0)), 0);
        // 枠の上（中心の真上、半径の中ほど）は不透明で指定の色
        let ring = at(13, 3);
        assert_eq!(alpha(ring), 255);
        assert_eq!(ring & 0xFF_FFFF, 0x25_63EB);
        // レンズの中は半透明の白
        let lens = at(13, 13);
        assert!((100..180).contains(&alpha(lens)), "{lens:08x}");
        assert_eq!(lens & 0xFF_FFFF, 0xFF_FFFF);
        // 柄（右下）は不透明
        assert_eq!(alpha(at(26, 26)), 255);
    }

    #[test]
    fn ico_header_and_directory() {
        let ico = ico_file(&[16, 32], ATTENTION);
        assert_eq!(&ico[0..6], &[0, 0, 1, 0, 2, 0]);
        // 1 つ目の項目：16×16、32 ビット、データは 6 + 16×2 = 38 バイト目から
        assert_eq!(ico[6], 16);
        assert_eq!(u16::from_le_bytes([ico[12], ico[13]]), 32);
        let len16 = u32::from_le_bytes(ico[14..18].try_into().unwrap());
        assert_eq!(len16, 40 + 16 * 16 * 4 + 4 * 16);
        assert_eq!(u32::from_le_bytes(ico[18..22].try_into().unwrap()), 38);
        // 2 つ目の項目の位置は 1 つ目の直後
        assert_eq!(
            u32::from_le_bytes(ico[34..38].try_into().unwrap()),
            38 + len16
        );
        assert_eq!(ico.len() as u32, 38 + len16 + 40 + 32 * 32 * 4 + 4 * 32);
    }
}
