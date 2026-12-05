//! GTK page surface with native-size measurement independent of texture resolution.
use gtk::{gdk, glib, graphene, prelude::*, subclass::prelude::*};
use ncat_presentation::ReaderView;

// Sizes are logical pixels: 100% follows the desktop scale like other apps,
// and GTK maps the full-resolution texture onto device pixels. GDK on X11 only
// has integer scales, so fractional desktops (e.g. KDE X11 at 125%) express
// the rest through Xft DPI, which GTK text and X11 browsers already follow.
pub(crate) fn layout_scale(display: &gdk::Display) -> f64 {
    if display.type_().name() != "GdkX11Display" {
        return 1.0;
    }
    x11_text_scale(gtk::Settings::for_display(display).gtk_xft_dpi())
}

/// `gtk-xft-dpi` is 1024 × DPI per logical pixel. Never shrink below 100%,
/// and bound absurd values from misconfigured resources.
fn x11_text_scale(xft_dpi: i32) -> f64 {
    if xft_dpi <= 0 {
        return 1.0;
    }
    (f64::from(xft_dpi) / 1024.0 / 96.0).clamp(1.0, 4.0)
}

/// Logical viewport in layout units; floor keeps fit inside the viewport.
pub(crate) fn layout_viewport(viewport: (i32, i32), scale: f64) -> (i32, i32) {
    let unit = |value: i32| (f64::from(value.max(1)) / scale).floor().max(1.0) as i32;
    (unit(viewport.0), unit(viewport.1))
}

fn layout_size(view: ReaderView, viewport: (i32, i32), display: &gdk::Display) -> (i32, i32) {
    let scale = layout_scale(display);
    view.scaled_picture_size(layout_viewport(viewport, scale), scale)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn x11_text_scale_follows_fractional_dpi_only_upwards() {
        assert_eq!(x11_text_scale(120 * 1024), 1.25);
        assert_eq!(x11_text_scale(96 * 1024), 1.0);
        assert_eq!(x11_text_scale(72 * 1024), 1.0);
        assert_eq!(x11_text_scale(-1), 1.0);
        assert_eq!(x11_text_scale(10_000 * 1024), 4.0);
        assert_eq!(layout_viewport((1000, 801), 1.25), (800, 640));
    }
}
mod imp {
    use super::*;
    use std::cell::{Cell, RefCell};

    #[derive(Default)]
    pub struct Picture {
        pub texture: RefCell<Option<gdk::MemoryTexture>>,
        pub view: Cell<ReaderView>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Picture {
        const NAME: &'static str = "NcatPagePicture";
        type Type = super::Picture;
        type ParentType = gtk::Widget;

        fn class_init(class: &mut Self::Class) {
            class.set_accessible_role(gtk::AccessibleRole::Img);
        }
    }

    impl ObjectImpl for Picture {}

    impl WidgetImpl for Picture {
        fn measure(&self, orientation: gtk::Orientation, _for_size: i32) -> (i32, i32, i32, i32) {
            let view = self.view.get();
            let size = if view.fit || self.texture.borrow().is_none() {
                1
            } else {
                let (width, height) = layout_size(view, (1, 1), &self.obj().display());
                if orientation == gtk::Orientation::Horizontal {
                    width
                } else {
                    height
                }
            };
            (size, size, -1, -1)
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let obj = self.obj();
            let texture = self.texture.borrow();
            let Some(texture) = texture.as_ref() else {
                return;
            };
            let viewport = (obj.width(), obj.height());
            let view = self.view.get();
            let (width, height) = layout_size(view, viewport, &obj.display());
            let (x, y) = view.picture_origin((width, height), viewport, (0, 0));
            snapshot.append_texture(
                texture,
                &graphene::Rect::new(x as f32, y as f32, width as f32, height as f32),
            );
        }
    }
}

glib::wrapper! {
    pub struct Picture(ObjectSubclass<imp::Picture>)
        @extends gtk::Widget, @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Picture {
    pub fn new() -> Self {
        let picture: Self = glib::Object::new();
        picture.set_focusable(true);
        picture.update_property(&[gtk::accessible::Property::Label("현재 만화 페이지")]);
        picture
    }

    pub fn texture(&self) -> Option<gdk::MemoryTexture> {
        self.imp().texture.borrow().clone()
    }

    pub fn set_texture(&self, texture: Option<gdk::MemoryTexture>) {
        self.imp().texture.replace(texture);
        self.queue_resize();
        self.queue_draw();
    }

    pub fn set_view(&self, view: ReaderView) {
        self.imp().view.set(view);
        let align = if view.fit {
            gtk::Align::Fill
        } else {
            // GtkViewport allocates at least the page's minimum size. Center
            // only within leftover space; an overflowing axis has none.
            gtk::Align::Center
        };
        self.set_halign(align);
        self.set_valign(align);
        self.queue_resize();
        self.queue_draw();
    }
}
