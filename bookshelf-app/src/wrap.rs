use gtk::glib;
use gtk::prelude::*;
use gtk::subclass::prelude::*;

const GAP: i32 = 8;

pub(crate) fn wrap_box() -> gtk::Box {
    let wrap = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    wrap.set_layout_manager(Some(glib::Object::new::<WrapLayout>()));
    wrap
}

pub(crate) fn clear(wrap: &gtk::Box) {
    while let Some(child) = wrap.first_child() {
        wrap.remove(&child);
    }
}

fn lines(widths: &[i32], width: i32) -> Vec<std::ops::Range<usize>> {
    let mut lines = vec![];
    let (mut start, mut used) = (0, 0);
    for (i, &w) in widths.iter().enumerate() {
        if i > start && used + GAP + w > width {
            lines.push(start..i);
            (start, used) = (i, 0);
        }
        used += if i > start { GAP + w } else { w };
    }
    if start < widths.len() {
        lines.push(start..widths.len());
    }
    lines
}

struct Plan {
    children: Vec<gtk::Widget>,
    widths: Vec<i32>,
    heights: Vec<i32>,
    lines: Vec<std::ops::Range<usize>>,
}

impl Plan {
    fn new(widget: &gtk::Widget, width: i32) -> Self {
        let mut children = vec![];
        let mut child = widget.first_child();
        while let Some(c) = child {
            child = c.next_sibling();
            if c.should_layout() {
                children.push(c);
            }
        }
        let widths: Vec<i32> = children
            .iter()
            .map(|c| {
                c.measure(gtk::Orientation::Horizontal, -1)
                    .1
                    .min(width.max(0))
            })
            .collect();
        let heights = children
            .iter()
            .zip(&widths)
            .map(|(c, &w)| c.measure(gtk::Orientation::Vertical, w).1)
            .collect();
        let lines = lines(&widths, width);
        Self {
            children,
            widths,
            heights,
            lines,
        }
    }

    fn line_height(&self, line: &std::ops::Range<usize>) -> i32 {
        self.heights[line.clone()]
            .iter()
            .copied()
            .max()
            .unwrap_or(0)
    }

    fn height(&self) -> i32 {
        let rows: i32 = self.lines.iter().map(|l| self.line_height(l)).sum();
        rows + GAP * (self.lines.len() as i32 - 1).max(0)
    }
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct WrapLayout;

    #[glib::object_subclass]
    impl ObjectSubclass for WrapLayout {
        const NAME: &'static str = "BookshelfWrapLayout";
        type Type = super::WrapLayout;
        type ParentType = gtk::LayoutManager;
    }

    impl ObjectImpl for WrapLayout {}

    impl LayoutManagerImpl for WrapLayout {
        fn request_mode(&self, _widget: &gtk::Widget) -> gtk::SizeRequestMode {
            gtk::SizeRequestMode::HeightForWidth
        }

        fn measure(
            &self,
            widget: &gtk::Widget,
            orientation: gtk::Orientation,
            for_size: i32,
        ) -> (i32, i32, i32, i32) {
            if orientation == gtk::Orientation::Horizontal {
                let (mut minimum, mut natural, mut count) = (0, 0, 0);
                let mut child = widget.first_child();
                while let Some(c) = child {
                    if c.should_layout() {
                        let (min, nat, _, _) = c.measure(orientation, -1);
                        minimum = minimum.max(min);
                        natural += nat;
                        count += 1;
                    }
                    child = c.next_sibling();
                }
                return (minimum, natural + GAP * (count - 1).max(0), -1, -1);
            }
            let width = if for_size < 0 { i32::MAX / 2 } else { for_size };
            let height = Plan::new(widget, width).height();
            (height, height, -1, -1)
        }

        fn allocate(&self, widget: &gtk::Widget, width: i32, _height: i32, _baseline: i32) {
            let plan = Plan::new(widget, width);
            let mut y = 0;
            for line in &plan.lines {
                let height = plan.line_height(line);
                let mut x = 0;
                for i in line.clone() {
                    let at = gtk::Allocation::new(x, y, plan.widths[i], height);
                    plan.children[i].size_allocate(&at, -1);
                    x += plan.widths[i] + GAP;
                }
                y += height + GAP;
            }
        }
    }
}

glib::wrapper! {
    pub struct WrapLayout(ObjectSubclass<imp::WrapLayout>)
        @extends gtk::LayoutManager;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn children_fill_a_line_then_wrap() {
        assert!(lines(&[], 100).is_empty());
        assert_eq!(lines(&[40, 40], 100), vec![0..2]);
        assert_eq!(lines(&[40, 40, 40], 100), [0..2, 2..3]);
        assert_eq!(lines(&[46, 46], 100), vec![0..2], "exactly full");
        assert_eq!(lines(&[47, 46], 100), [0..1, 1..2]);
        assert_eq!(
            lines(&[150, 20], 100),
            [0..1, 1..2],
            "too wide: a line of its own"
        );
    }
}
