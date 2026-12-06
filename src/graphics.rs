use gtk::{DrawingArea, cairo::Context, glib, prelude::*};
use std::{
    cell::{Cell, RefCell},
    f64::consts::TAU,
    rc::Rc,
};

pub fn mark(context: &Context, width: f64, height: f64) {
    let scale = width.min(height) / 32.0;
    context.translate((width - 32.0 * scale) / 2.0, (height - 32.0 * scale) / 2.0);
    context.scale(scale, scale);
    gray(context, 0.92);
    context.rectangle(0.0, 0.0, 32.0, 32.0);
    let _ = context.fill();
    gray(context, 0.07);
    context.set_line_width(1.55);
    context.set_line_join(gtk::cairo::LineJoin::Round);
    line(
        context,
        &[(12., 7.), (20., 7.), (20., 10.5), (12., 10.5), (12., 7.)],
    );
    line(
        context,
        &[
            (13.5, 11.),
            (13.5, 13.),
            (9.5, 17.),
            (9.5, 24.),
            (11., 25.5),
            (21., 25.5),
            (22.5, 24.),
            (22.5, 17.),
            (18.5, 13.),
            (18.5, 11.),
        ],
    );
    line(context, &[(13., 17.4), (15.9, 19.7), (13., 22.)]);
    line(context, &[(17.5, 22.), (20., 22.)]);
}

pub struct Artwork {
    pub view: DrawingArea,
    phase: Rc<Cell<f64>>,
    tick: RefCell<Option<gtk::TickCallbackId>>,
}

impl Artwork {
    pub fn new(setup: bool) -> Self {
        let view = DrawingArea::builder()
            .content_width(if setup { 265 } else { 120 })
            .content_height(if setup { 300 } else { 218 })
            .hexpand(true)
            .build();
        let phase = Rc::new(Cell::new(0.0_f64));
        let drawing_phase = phase.clone();
        view.set_draw_func(move |_, context, w, h| {
            let time = drawing_phase.get();
            draw(
                context,
                f64::from(w),
                f64::from(h),
                time,
                setup && time > 0.0,
            );
        });
        Self {
            view,
            phase,
            tick: RefCell::new(None),
        }
    }

    pub fn set_motion(&self, enabled: bool) {
        let mut tick = self.tick.borrow_mut();
        if enabled && tick.is_none() {
            let phase = self.phase.clone();
            let first_frame = Cell::new(None);
            let last_draw = Cell::new(0);
            *tick = Some(self.view.add_tick_callback(move |view, clock| {
                let now = clock.frame_time();
                if !view.is_mapped() || now - last_draw.get() < 32_000 {
                    return glib::ControlFlow::Continue;
                }
                last_draw.set(now);
                let start = first_frame.get().unwrap_or(now);
                first_frame.set(Some(start));
                phase.set((now - start) as f64 / 1_000_000.0);
                view.queue_draw();
                glib::ControlFlow::Continue
            }));
        } else if !enabled && let Some(callback) = tick.take() {
            callback.remove();
            self.phase.set(0.0);
            self.view.queue_draw();
        }
    }
}

fn draw(context: &Context, width: f64, height: f64, time: f64, animated: bool) {
    let scale = (width / 310.0).min(height / 222.0);
    context.translate(
        (width - 310.0 * scale) / 2.0,
        (height - 222.0 * scale) / 2.0,
    );
    context.scale(scale, scale);
    for x in (15..301).step_by(9) {
        for y in (15..216).step_by(9) {
            let (x, y) = (f64::from(x), f64::from(y));
            let distance = ((x - 160.0) / 160.0).hypot((y - 108.0) / 103.0);
            let scan = if animated {
                (-(y - 15.0 - time * 30.0 % 194.0).abs() / 14.0).exp() * 0.22
            } else {
                0.0
            };
            context.set_source_rgba(0.76, 0.76, 0.76, (0.20 - distance * 0.12).max(0.0) + scan);
            context.rectangle(x, y, 1.2, 1.2);
            let _ = context.fill();
        }
    }
    context.set_line_width(1.0);
    gray(context, 0.29);
    for (x, y) in [
        (24., 27.),
        (285., 27.),
        (24., 195.),
        (285., 195.),
        (66., 111.),
        (244., 111.),
    ] {
        line(context, &[(x - 4., y), (x + 4., y)]);
        line(context, &[(x, y - 4.), (x, y + 4.)]);
    }
    context.set_dash(&[3.0, 5.0], 0.0);
    line(context, &[(48., 111.), (260., 111.)]);
    line(context, &[(155., 19.), (155., 203.)]);
    context.set_dash(&[], 0.0);

    if animated {
        let sweep = (time * 0.88) % TAU;
        let _ = context.save();
        context.translate(155., 111.);
        context.scale(1.0, 0.72);
        context.set_source_rgba(0.72, 0.72, 0.72, 0.26);
        context.set_dash(&[2.0, 5.0], 0.0);
        context.arc(0., 0., 91., 0., TAU);
        let _ = context.stroke();
        context.set_dash(&[], 0.0);
        gray(context, 0.83);
        context.arc(91. * sweep.cos(), 91. * sweep.sin(), 2.4, 0., TAU);
        let _ = context.fill();
        let _ = context.restore();
    }

    context.translate(155., 112. + 6.0 * (time * 1.6).sin());
    context.rotate((-24.0 + 3.5 * (time * 1.2).sin()).to_radians());
    context.set_line_join(gtk::cairo::LineJoin::Round);
    context.set_line_width(1.55);
    trace(
        context,
        &[
            (-20., -55.),
            (-20., -35.),
            (-43., -13.),
            (-43., 65.),
            (-35., 74.),
            (35., 74.),
            (43., 65.),
            (43., -13.),
            (20., -35.),
            (20., -55.),
        ],
    );
    context.close_path();
    filled_outline(context, 0.09, 0.81);
    gray(context, 0.33);
    line(
        context,
        &[(31., -15.), (34., -9.), (34., 59.), (28., 65.), (-26., 65.)],
    );
    line(context, &[(-30., -14.), (-14., -30.), (-14., -50.)]);
    context.rectangle(-24., -72., 48., 19.);
    filled_outline(context, 0.18, 0.82);
    gray(context, 0.44);
    context.set_line_width(1.0);
    for x in (-17..20).step_by(6).map(f64::from) {
        line(context, &[(x, -67.), (x, -58.)]);
    }
    context.rectangle(-33., 2., 66., 41.);
    filled_outline(context, 0.17, 0.55);
    gray(context, 0.88);
    context.set_line_width(2.8);
    line(context, &[(-17., 14.), (-6., 22.5), (-17., 31.)]);
    line(context, &[(0., 31.), (17., 31.)]);
}

fn gray(context: &Context, gray: f64) {
    context.set_source_rgb(gray, gray, gray);
}

fn trace(context: &Context, points: &[(f64, f64)]) {
    let (x, y) = points[0];
    context.move_to(x, y);
    for &(x, y) in &points[1..] {
        context.line_to(x, y);
    }
}

fn line(context: &Context, points: &[(f64, f64)]) {
    trace(context, points);
    let _ = context.stroke();
}

fn filled_outline(context: &Context, fill: f64, outline: f64) {
    gray(context, fill);
    let _ = context.fill_preserve();
    gray(context, outline);
    let _ = context.stroke();
}
