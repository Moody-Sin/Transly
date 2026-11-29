//! Linux（X11）屏幕捕获：使用 `xcb` `GetImage`，避免 Wayland portal 落盘及无 `zwlr_layer_shell_v1` 时的置顶限制。

use transly_core::{
    bgrx_to_rgba_in_place, detect_wayland_session, map_capture_error, MonitorRect, OcrErrorDto,
};
use xcb::{randr, x};

fn mapped(raw: String) -> OcrErrorDto {
    OcrErrorDto::new(map_capture_error(&raw), raw)
}

pub fn capture_monitor(monitor: &MonitorRect) -> Result<image::RgbaImage, OcrErrorDto> {
    if detect_wayland_session(
        std::env::var("XDG_SESSION_TYPE").ok().as_deref(),
        std::env::var("WAYLAND_DISPLAY").ok().as_deref(),
    ) {
        let desktop = std::env::var("XDG_CURRENT_DESKTOP").ok();
        return Err(OcrErrorDto::wayland_unsupported_with_desktop(
            desktop.as_deref(),
        ));
    }

    let (conn, screen_num) = xcb::Connection::connect(None)
        .map_err(|e| mapped(format!("Unable to open X display: {e}")))?;

    let setup = conn.get_setup();
    let screen = setup
        .roots()
        .nth(screen_num as usize)
        .ok_or_else(|| OcrErrorDto::capture_failed("X11 屏幕索引越界，无法定位根窗口"))?;
    let root = screen.root();

    let geometry = resolve_geometry(&conn, root, monitor);

    // 多屏拼接虚拟坐标可能超出 X11 协议 i16/u16 范围，须显式 try_from 校验防截错区域
    let x = i16::try_from(geometry.x)
        .map_err(|_| OcrErrorDto::capture_failed("显示器横向坐标超出 X11 协议 i16 范围"))?;
    let y = i16::try_from(geometry.y)
        .map_err(|_| OcrErrorDto::capture_failed("显示器纵向坐标超出 X11 协议 i16 范围"))?;
    let width = u16::try_from(geometry.width)
        .map_err(|_| OcrErrorDto::capture_failed("显示器宽度超出 X11 协议 u16 范围"))?;
    let height = u16::try_from(geometry.height)
        .map_err(|_| OcrErrorDto::capture_failed("显示器高度超出 X11 协议 u16 范围"))?;
    if width == 0 || height == 0 {
        return Err(OcrErrorDto::capture_failed("显示器尺寸为零，无法捕获"));
    }

    let cookie = conn.send_request(&x::GetImage {
        format: x::ImageFormat::ZPixmap,
        drawable: x::Drawable::Window(root),
        x,
        y,
        width,
        height,
        plane_mask: u32::MAX,
    });
    let reply = conn
        .wait_for_reply(cookie)
        .map_err(|e| mapped(format!("XCB GetImage failed: {e}")))?;

    // ZPixmap 下 24/32 位色深对应每像素 4 字节 BGRX 布局
    let depth = reply.depth();
    if depth != 24 && depth != 32 {
        return Err(OcrErrorDto::capture_failed(format!(
            "不支持的 X11 色深 {depth}（本实现仅支持 24/32 位、每像素 4 字节的 BGRX 布局）"
        )));
    }

    // X11 ZPixmap bpp=32 时按 32 位对齐，行跨距等于 width * 4
    let data = reply.data();
    let stride = width as usize * 4;
    let needed = stride * height as usize;
    if data.len() < needed {
        return Err(OcrErrorDto::capture_failed(format!(
            "X11 返回的像素数据长度不足（{} < {needed}）",
            data.len()
        )));
    }

    let mut rgba = data[..needed].to_vec();
    bgrx_to_rgba_in_place(&mut rgba);

    image::RgbaImage::from_raw(u32::from(width), u32::from(height), rgba)
        .ok_or_else(|| OcrErrorDto::capture_failed("构建冻结帧内存位图失败"))
}

struct Geometry {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

/// 以 X11 randr 为权威视图校准请求几何，校验失败时回退原值。
fn resolve_geometry(conn: &xcb::Connection, root: x::Window, requested: &MonitorRect) -> Geometry {
    let fallback = Geometry {
        x: requested.x,
        y: requested.y,
        width: requested.width,
        height: requested.height,
    };

    let cookie = conn.send_request(&randr::GetMonitors {
        window: root,
        get_active: true,
    });
    let Ok(reply) = conn.wait_for_reply(cookie) else {
        return fallback;
    };

    for m in reply.monitors() {
        let (mx, my) = (i32::from(m.x()), i32::from(m.y()));
        let (mw, mh) = (u32::from(m.width()), u32::from(m.height()));
        // 允许 ±1 像素取整误差：tao 的物理量在非整数缩放系数下末位会漂移 1 像素
        if (mx - requested.x).abs() <= 1
            && (my - requested.y).abs() <= 1
            && mw.abs_diff(requested.width) <= 1
            && mh.abs_diff(requested.height) <= 1
        {
            return Geometry {
                x: mx,
                y: my,
                width: mw,
                height: mh,
            };
        }
    }

    fallback
}
