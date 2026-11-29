use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct NormRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl NormRect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub const fn zero() -> Self {
        Self::new(0.0, 0.0, 0.0, 0.0)
    }

    pub fn from_pixels_in(px: u32, py: u32, pw: u32, ph: u32, img_w: u32, img_h: u32) -> Self {
        if img_w == 0 || img_h == 0 {
            return Self::zero();
        }
        let w = img_w as f32;
        let h = img_h as f32;
        Self::new(px as f32 / w, py as f32 / h, pw as f32 / w, ph as f32 / h)
    }

    /// macOS Vision `boundingBox()` 原点在左下、y 向上（`y` 为矩形下边缘），需转为左上原点。
    pub fn from_vision_norm(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self::new(x, 1.0 - y - h, w, h)
    }

    pub fn to_vision_norm(&self) -> (f32, f32, f32, f32) {
        (self.x, 1.0 - self.y - self.h, self.w, self.h)
    }

    pub fn map_from_subrect(&self, inner: &NormRect) -> NormRect {
        if !(self.w > 0.0 && self.h > 0.0) {
            return NormRect::zero();
        }
        Self::new(
            self.x + inner.x * self.w,
            self.y + inner.y * self.h,
            inner.w * self.w,
            inner.h * self.h,
        )
    }

    pub fn to_pixels_in(&self, img_w: u32, img_h: u32) -> (u32, u32, u32, u32) {
        if img_w == 0 || img_h == 0 {
            return (0, 0, 0, 0);
        }
        let c = self.clamped_unit();

        let px = (c.x * img_w as f32).floor().max(0.0) as u32;
        let py = (c.y * img_h as f32).floor().max(0.0) as u32;

        let right = ((c.x + c.w) * img_w as f32).ceil().max(0.0) as u32;
        let bottom = ((c.y + c.h) * img_h as f32).ceil().max(0.0) as u32;

        let right = right.min(img_w);
        let bottom = bottom.min(img_h);
        let px = px.min(img_w.saturating_sub(1));
        let py = py.min(img_h.saturating_sub(1));

        let pw = right.saturating_sub(px).max(1).min(img_w - px);
        let ph = bottom.saturating_sub(py).max(1).min(img_h - py);
        (px, py, pw, ph)
    }

    pub fn clamped_unit(&self) -> Self {
        let x = sanitize(self.x);
        let y = sanitize(self.y);
        let w = sanitize(self.w);
        let h = sanitize(self.h);

        let x = x.clamp(0.0, 1.0);
        let y = y.clamp(0.0, 1.0);
        let w = w.clamp(0.0, 1.0 - x);
        let h = h.clamp(0.0, 1.0 - y);
        Self::new(x, y, w, h)
    }

    pub fn is_degenerate(&self, img_w: u32, img_h: u32, min_px: u32) -> bool {
        if img_w == 0 || img_h == 0 {
            return true;
        }
        let w_px = self.w.abs() * img_w as f32;
        let h_px = self.h.abs() * img_h as f32;
        w_px < min_px as f32 || h_px < min_px as f32
    }

    pub fn from_corners(ax: f32, ay: f32, bx: f32, by: f32) -> Self {
        let (x0, x1) = if ax <= bx { (ax, bx) } else { (bx, ax) };
        let (y0, y1) = if ay <= by { (ay, by) } else { (by, ay) };
        Self::new(x0, y0, x1 - x0, y1 - y0)
    }

    pub fn translated(&self, dx: f32, dy: f32) -> Self {
        Self::new(self.x + dx, self.y + dy, self.w, self.h)
    }
}

fn sanitize(v: f32) -> f32 {
    if v.is_finite() {
        v
    } else {
        0.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct MonitorRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub scale_factor: f64,
}

/// tao 在 Linux 上的 `cursor_position()` 返回物理坐标，而 `monitor_from_point()` 直接把入参传给吃逻辑坐标的 GDK `monitor_at_point()`，因此这里全程使用物理坐标判定。
pub fn find_monitor_for_point(cursor: (i32, i32), monitors: &[MonitorRect]) -> Option<usize> {
    if monitors.is_empty() {
        return None;
    }

    let (cx, cy) = cursor;
    monitors.iter().position(|m| {
        if m.width == 0 || m.height == 0 {
            return false;
        }
        let (x0, y0) = (m.x as i64, m.y as i64);
        let x1 = x0 + m.width as i64;
        let y1 = y0 + m.height as i64;
        let (cx, cy) = (cx as i64, cy as i64);
        cx >= x0 && cx < x1 && cy >= y0 && cy < y1
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPS: f32 = 1e-6;

    fn approx(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-5
    }

    #[test]
    fn test_from_pixels_in_basic() {
        let r = NormRect::from_pixels_in(100, 50, 200, 100, 1000, 500);
        assert!(approx(r.x, 0.1));
        assert!(approx(r.y, 0.1));
        assert!(approx(r.w, 0.2));
        assert!(approx(r.h, 0.2));
    }

    #[test]
    fn test_from_pixels_in_uses_downsampled_denominator() {
        let (nw, nh) = crate::ocr::clamp_dimensions(5200, 2600, 2600);
        assert_eq!((nw, nh), (2600, 1300));

        let r = NormRect::from_pixels_in(650, 325, 260, 130, nw, nh);

        let expected = NormRect::from_pixels_in(1300, 650, 520, 260, 5200, 2600);
        assert!(approx(r.x, expected.x), "x 偏移：{} vs {}", r.x, expected.x);
        assert!(approx(r.y, expected.y));
        assert!(approx(r.w, expected.w));
        assert!(approx(r.h, expected.h));

        let wrong = NormRect::from_pixels_in(650, 325, 260, 130, 5200, 2600);
        assert!(
            !approx(wrong.x, expected.x),
            "分母写错却不影响结果，测试无效"
        );
    }

    #[test]
    fn test_from_pixels_in_zero_image() {
        let r = NormRect::from_pixels_in(0, 0, 10, 10, 0, 0);
        assert_eq!(r, NormRect::zero());
    }

    #[test]
    fn test_from_vision_norm_flips_y() {
        let r = NormRect::from_vision_norm(0.1, 0.8, 0.2, 0.1);
        assert!(approx(r.x, 0.1));
        assert!(approx(r.y, 0.1), "y 应翻转为 0.1，实际 {}", r.y);
        assert!(approx(r.w, 0.2));
        assert!(approx(r.h, 0.1));

        let bottom = NormRect::from_vision_norm(0.0, 0.0, 0.5, 0.05);
        assert!(approx(bottom.y, 0.95), "实际 {}", bottom.y);
    }

    #[test]
    fn test_vision_norm_roundtrip() {
        let orig = NormRect::new(0.25, 0.35, 0.4, 0.2);
        let (vx, vy, vw, vh) = orig.to_vision_norm();
        let back = NormRect::from_vision_norm(vx, vy, vw, vh);
        assert!(approx(back.x, orig.x));
        assert!(approx(back.y, orig.y));
        assert!(approx(back.w, orig.w));
        assert!(approx(back.h, orig.h));
    }

    #[test]
    fn test_map_from_subrect_full_image_is_identity() {
        let full = NormRect::new(0.0, 0.0, 1.0, 1.0);
        let inner = NormRect::new(0.1, 0.2, 0.3, 0.4);
        let m = full.map_from_subrect(&inner);
        assert!(approx(m.x, inner.x));
        assert!(approx(m.y, inner.y));
        assert!(approx(m.w, inner.w));
        assert!(approx(m.h, inner.h));
    }

    #[test]
    fn test_map_from_subrect_bottom_right_selection() {
        let sel = NormRect::new(0.6, 0.6, 0.4, 0.4);

        let corner = sel.map_from_subrect(&NormRect::new(0.5, 0.5, 0.5, 0.5));
        assert!(approx(corner.x, 0.8), "漏加选区原点：{}", corner.x);
        assert!(approx(corner.y, 0.8), "漏加选区原点：{}", corner.y);
        assert!(approx(corner.w, 0.2), "漏乘选区宽：{}", corner.w);
        assert!(approx(corner.h, 0.2), "漏乘选区高：{}", corner.h);

        let whole = sel.map_from_subrect(&NormRect::new(0.0, 0.0, 1.0, 1.0));
        assert!(approx(whole.x, sel.x));
        assert!(approx(whole.y, sel.y));
        assert!(approx(whole.w, sel.w));
        assert!(approx(whole.h, sel.h));
    }

    #[test]
    fn test_map_from_subrect_centered_selection() {
        let sel = NormRect::new(0.25, 0.5, 0.5, 0.25);
        let m = sel.map_from_subrect(&NormRect::new(0.2, 0.4, 0.4, 0.4));
        assert!(approx(m.x, 0.35));
        assert!(approx(m.y, 0.6));
        assert!(approx(m.w, 0.2));
        assert!(approx(m.h, 0.1));
    }

    #[test]
    fn test_map_from_subrect_round_trips_cropped_normalization() {
        let (img_w, img_h) = (1000u32, 800u32);
        let sel = NormRect::new(0.5, 0.25, 0.3, 0.5);
        let (cx, cy, cw, ch) = sel.to_pixels_in(img_w, img_h);
        assert_eq!((cx, cy, cw, ch), (500, 200, 300, 400), "裁剪矩形与预期不符");

        let inner = NormRect::from_pixels_in(60, 40, 120, 80, cw, ch);
        let mapped = sel.map_from_subrect(&inner);

        let direct = NormRect::from_pixels_in(cx + 60, cy + 40, 120, 80, img_w, img_h);
        assert!(
            approx(mapped.x, direct.x),
            "x：{} vs {}",
            mapped.x,
            direct.x
        );
        assert!(
            approx(mapped.y, direct.y),
            "y：{} vs {}",
            mapped.y,
            direct.y
        );
        assert!(
            approx(mapped.w, direct.w),
            "w：{} vs {}",
            mapped.w,
            direct.w
        );
        assert!(
            approx(mapped.h, direct.h),
            "h：{} vs {}",
            mapped.h,
            direct.h
        );
    }

    #[test]
    fn test_map_from_subrect_degenerate_selection_returns_zero() {
        let inner = NormRect::new(0.1, 0.1, 0.2, 0.2);

        for sel in [
            NormRect::new(0.3, 0.3, 0.0, 0.4),
            NormRect::new(0.3, 0.3, 0.4, 0.0),
            NormRect::zero(),
            NormRect::new(0.1, 0.1, -0.2, 0.3),
            NormRect::new(0.1, 0.1, 0.2, f32::NAN),
        ] {
            assert_eq!(
                sel.map_from_subrect(&inner),
                NormRect::zero(),
                "退化选区 {sel:?} 应返回零矩形"
            );
        }

        let sel = NormRect::new(0.4, 0.5, 0.2, 0.2);
        assert_eq!(
            sel.map_from_subrect(&NormRect::zero()),
            NormRect::new(0.4, 0.5, 0.0, 0.0)
        );
    }

    #[test]
    fn test_to_pixels_in_basic() {
        let r = NormRect::new(0.1, 0.2, 0.3, 0.4);
        let (px, py, pw, ph) = r.to_pixels_in(1000, 500);
        assert_eq!(px, 100);
        assert_eq!(py, 100);
        assert_eq!(pw, 300);
        assert_eq!(ph, 200);
    }

    #[test]
    fn test_to_pixels_in_clamps_after_rounding() {
        let r = NormRect::new(0.9, 0.9, 0.1, 0.1);
        let (px, py, pw, ph) = r.to_pixels_in(999, 999);
        assert!(px + pw <= 999, "右边界越界：{}+{} > 999", px, pw);
        assert!(py + ph <= 999);

        let r2 = NormRect::new(0.9999999, 0.9999999, 0.0000001, 0.0000001);
        let (px2, py2, pw2, ph2) = r2.to_pixels_in(100, 100);
        assert!(px2 + pw2 <= 100);
        assert!(py2 + ph2 <= 100);
        assert!(pw2 >= 1 && ph2 >= 1, "宽高至少 1px");
    }

    #[test]
    fn test_to_pixels_in_zero_size() {
        let r = NormRect::new(0.1, 0.1, 0.1, 0.1);
        assert_eq!(r.to_pixels_in(0, 0), (0, 0, 0, 0));
    }

    #[test]
    fn test_clamped_unit_clamps_both_edges() {
        let r = NormRect::new(0.8, 0.9, 0.5, 0.5).clamped_unit();
        assert!(approx(r.x, 0.8));
        assert!(r.x + r.w <= 1.0 + EPS, "右边界未钳制：{}", r.x + r.w);
        assert!(r.y + r.h <= 1.0 + EPS, "下边界未钳制：{}", r.y + r.h);
        assert!(approx(r.w, 0.2), "宽应被裁剪为 0.2，实际 {}", r.w);
        assert!(approx(r.h, 0.1));

        let neg = NormRect::new(-0.5, -0.5, 0.3, 0.3).clamped_unit();
        assert!(approx(neg.x, 0.0));
        assert!(approx(neg.y, 0.0));
        assert!(approx(neg.w, 0.3), "负原点不应改变宽度");
    }

    #[test]
    fn test_clamped_unit_handles_nan() {
        let r = NormRect::new(f32::NAN, f32::INFINITY, f32::NAN, f32::NEG_INFINITY).clamped_unit();
        assert!(r.x.is_finite() && r.y.is_finite() && r.w.is_finite() && r.h.is_finite());
        assert!(r.x >= 0.0 && r.y >= 0.0 && r.w >= 0.0 && r.h >= 0.0);
    }

    #[test]
    fn test_is_degenerate_boundary() {
        let exactly_8 = NormRect::new(0.1, 0.1, 0.008, 0.008);
        assert!(
            !exactly_8.is_degenerate(1000, 1000, 8),
            "恰好 8px 应视为有效"
        );

        let just_under = NormRect::new(0.1, 0.1, 0.0079, 0.5);
        assert!(
            just_under.is_degenerate(1000, 1000, 8),
            "不足 8px 应视为退化"
        );

        let thin = NormRect::new(0.1, 0.1, 0.5, 0.001);
        assert!(thin.is_degenerate(1000, 1000, 8));

        assert!(NormRect::zero().is_degenerate(0, 0, 8));
    }

    #[test]
    fn test_from_corners_normalizes_reverse_drag() {
        let fwd = NormRect::from_corners(0.2, 0.2, 0.6, 0.5);
        let rev1 = NormRect::from_corners(0.6, 0.2, 0.2, 0.5);
        let rev2 = NormRect::from_corners(0.2, 0.5, 0.6, 0.2);
        let rev3 = NormRect::from_corners(0.6, 0.5, 0.2, 0.2);

        for (name, r) in [("rev1", rev1), ("rev2", rev2), ("rev3", rev3)] {
            assert!(approx(r.x, fwd.x), "{name} x 不一致");
            assert!(approx(r.y, fwd.y), "{name} y 不一致");
            assert!(approx(r.w, fwd.w), "{name} w 不一致");
            assert!(approx(r.h, fwd.h), "{name} h 不一致");
        }
    }

    #[test]
    fn test_find_monitor_for_point_single() {
        let m = MonitorRect {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
            scale_factor: 1.0,
        };
        assert_eq!(find_monitor_for_point((500, 500), &[m]), Some(0));
        assert_eq!(find_monitor_for_point((1920, 500), &[m]), None);
        assert_eq!(find_monitor_for_point((1919, 1079), &[m]), Some(0));
    }

    #[test]
    fn test_find_monitor_for_point_negative_secondary() {
        let monitors = [
            MonitorRect {
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
                scale_factor: 1.0,
            },
            MonitorRect {
                x: -1920,
                y: 0,
                width: 1920,
                height: 1080,
                scale_factor: 1.0,
            },
        ];
        assert_eq!(find_monitor_for_point((-100, 500), &monitors), Some(1));
        assert_eq!(find_monitor_for_point((100, 500), &monitors), Some(0));
        assert_eq!(find_monitor_for_point((-1920, 0), &monitors), Some(1));
        assert_eq!(find_monitor_for_point((0, 0), &monitors), Some(0));
    }

    #[test]
    fn test_find_monitor_for_point_mixed_dpi_uses_physical() {
        let monitors = [
            MonitorRect {
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
                scale_factor: 1.0,
            },
            MonitorRect {
                x: 1920,
                y: 0,
                width: 3840,
                height: 2160,
                scale_factor: 2.0,
            },
        ];
        assert_eq!(find_monitor_for_point((2500, 500), &monitors), Some(1));
        assert_eq!(find_monitor_for_point((3800, 2000), &monitors), Some(1));
        assert_eq!(find_monitor_for_point((5759, 2159), &monitors), Some(1));
        assert_eq!(find_monitor_for_point((5760, 2159), &monitors), None);
    }

    #[test]
    fn test_find_monitor_for_point_gap_returns_none() {
        let monitors = [
            MonitorRect {
                x: 0,
                y: 0,
                width: 1000,
                height: 1000,
                scale_factor: 1.0,
            },
            MonitorRect {
                x: 2000,
                y: 0,
                width: 1000,
                height: 1000,
                scale_factor: 1.0,
            },
        ];
        assert_eq!(find_monitor_for_point((1500, 500), &monitors), None);
        assert_eq!(find_monitor_for_point((500, 500), &monitors), Some(0));
        assert_eq!(find_monitor_for_point((2500, 500), &monitors), Some(1));
        assert_eq!(find_monitor_for_point((500, 1500), &monitors), None);
    }

    #[test]
    fn test_find_monitor_for_point_empty() {
        assert_eq!(find_monitor_for_point((0, 0), &[]), None);
    }

    #[test]
    fn test_find_monitor_for_point_zero_dimension_ignored() {
        let m = MonitorRect {
            x: 0,
            y: 0,
            width: 0,
            height: 1080,
            scale_factor: 1.0,
        };
        assert_eq!(find_monitor_for_point((0, 500), &[m]), None);
    }

    #[test]
    fn test_translated() {
        let r = NormRect::new(0.1, 0.1, 0.2, 0.2).translated(0.05, -0.05);
        assert!(approx(r.x, 0.15));
        assert!(approx(r.y, 0.05));
        assert!(approx(r.w, 0.2), "平移不改变尺寸");
    }
}
