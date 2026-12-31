//! Small things that move on top of painted content. The compositor runs all of them; once
//! started they cost the program nothing. Sizes are physical pixels.
use crate::gfx::{Gfx, Layer};
use crate::glass::{bloom, ease, fade, go, put, span, ui_color};
use crate::painter::TextStyle;
use smooth_motion::{Motion, Spring};
use smooth_shapes::color::Color;
use smooth_shapes::{rect, Rect};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;
use windows::core::*;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

fn v2(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}
fn v3(x: f32, y: f32) -> Vector3 {
    Vector3 { X: x, Y: y, Z: 0.0 }
}

/// Move a visual to a place, on a spring or at once.
pub fn glide(v: &impl Interface, x: f32, y: f32, on: Option<Spring>) -> Result<()> {
    let v: Visual = v.cast()?;
    match on {
        Some(s) => {
            go(&v, h!("Offset.X"), None, x, Some(s), Duration::ZERO)?;
            go(&v, h!("Offset.Y"), None, y, Some(s), Duration::ZERO)
        }
        None => {
            v.SetOffset(v3(x, y))?;
            put(&v, h!("Offset.X"), x)?;
            put(&v, h!("Offset.Y"), y)
        }
    }
}

/// A rounded outline or highlight that glides from place to place.
pub struct Frame {
    pub visual: ShapeVisual,
    geo: CompositionRoundedRectangleGeometry,
    shape: CompositionSpriteShape,
    line: f32,
    at: Cell<Option<Rect>>,
}

impl Frame {
    /// `line`: thickness of the outline; 0 for a filled highlight.
    pub fn new(gfx: &Gfx, area: (f32, f32), line: f32, col: Color) -> Result<Frame> {
        let c = &gfx.compositor;
        let visual = c.CreateShapeVisual()?;
        visual.SetSize(v2(area.0, area.1))?;
        visual.SetOpacity(0.0)?;
        let geo = c.CreateRoundedRectangleGeometry()?;
        let shape = c.CreateSpriteShapeWithGeometry(&geo)?;
        if line > 0.0 {
            shape.SetStrokeThickness(line)?;
        }
        visual.Shapes()?.Append(&shape)?;
        let f = Frame { visual, geo, shape, line, at: Cell::new(None) };
        f.color(gfx, col)?;
        Ok(f)
    }
    pub fn color(&self, gfx: &Gfx, col: Color) -> Result<()> {
        let b = gfx.compositor.CreateColorBrushWithColor(ui_color(col))?;
        if self.line > 0.0 {
            self.shape.SetStrokeBrush(&b)
        } else {
            self.shape.SetFillBrush(&b)
        }
    }
    pub fn at(&self) -> Option<Rect> {
        self.at.get()
    }
    /// Glides when it is already showing, otherwise appears in place.
    pub fn go(&self, r: Rect, radius: f32, on: Option<Spring>, time: Duration) -> Result<()> {
        let was = self.at.replace(Some(r));
        if was == Some(r) {
            return Ok(());
        }
        let i = self.line / 2.0;
        let a = r.inset(i, i);
        let q = (radius - i).max(0.0).min(a.w / 2.0).min(a.h / 2.0);
        self.geo.SetCornerRadius(v2(q, q))?;
        match on.filter(|_| was.is_some()) {
            Some(k) => self.shape_to(a, k)?,
            None => {
                self.geo.SetOffset(v2(a.x, a.y))?;
                self.geo.SetSize(v2(a.w, a.h))?;
                Self::parts(a).into_iter().try_for_each(|(n, v)| put(&self.geo, n, v))?;
            }
        }
        if was.is_none() {
            fade(&self.visual, None, 1.0, time, Duration::ZERO)?;
        }
        Ok(())
    }
    fn shape_to(&self, a: Rect, on: Spring) -> Result<()> {
        Self::parts(a).into_iter().try_for_each(|(n, v)| go(&self.geo, n, None, v, Some(on), Duration::ZERO))
    }
    fn parts(a: Rect) -> [(&'static HSTRING, f32); 4] {
        [(h!("Offset.X"), a.x), (h!("Offset.Y"), a.y), (h!("Size.X"), a.w), (h!("Size.Y"), a.h)]
    }
    /// Draw in by `by` under a finger, and out again with 0.
    pub fn squeeze(&self, by: f32, on: Option<Spring>) -> Result<()> {
        let i = self.line / 2.0 + by;
        match (self.at.get(), on) {
            (Some(r), Some(s)) => self.shape_to(r.inset(i, i), s),
            _ => Ok(()),
        }
    }
    pub fn hide(&self, time: Duration) -> Result<()> {
        if self.at.take().is_some() {
            fade(&self.visual, None, 0.0, time, Duration::ZERO)?;
        }
        Ok(())
    }
}

/// Bars that dance to the music.
pub struct Wave {
    pub visual: ShapeVisual,
    props: CompositionPropertySet,
    shapes: Vec<CompositionSpriteShape>,
}
const BAR: [&HSTRING; 5] = [h!("a"), h!("b"), h!("c"), h!("d"), h!("e")];

impl Wave {
    pub fn new(gfx: &Gfx, r: Rect, col: Color) -> Result<Wave> {
        let c = &gfx.compositor;
        let visual = c.CreateShapeVisual()?;
        visual.SetSize(v2(r.w, r.h))?;
        visual.SetOffset(v3(r.x, r.y))?;
        let props = c.CreatePropertySet()?;
        let step = r.w / BAR.len() as f32;
        let w = (step * 0.62).round().max(2.0);
        let mut shapes = vec![];
        for (i, n) in BAR.iter().enumerate() {
            props.InsertScalar(n, 0.0)?;
            let geo = c.CreateRoundedRectangleGeometry()?;
            geo.SetCornerRadius(v2(w / 2.0, w / 2.0))?;
            let x = (i as f32 * step + (step - w) / 2.0).round();
            let tall = format!("({w} + ({} - {w}) * p.{n})", r.h);
            for (name, e) in [(h!("Size"), format!("Vector2({w}, {tall})")), (h!("Offset"), format!("Vector2({x}, ({} - {tall}) / 2)", r.h))] {
                let e = c.CreateExpressionAnimationWithExpression(&HSTRING::from(e))?;
                e.SetReferenceParameter(h!("p"), &props)?;
                geo.StartAnimation(name, &e)?;
            }
            let s = c.CreateSpriteShapeWithGeometry(&geo)?;
            visual.Shapes()?.Append(&s)?;
            shapes.push(s);
        }
        let w = Wave { visual, props, shapes };
        w.color(gfx, col)?;
        Ok(w)
    }
    pub fn color(&self, gfx: &Gfx, col: Color) -> Result<()> {
        let b = gfx.compositor.CreateColorBrushWithColor(ui_color(col))?;
        self.shapes.iter().try_for_each(|s| s.SetFillBrush(&b))
    }
    /// Loudness of each bar, 0–1; it is reached in `time`.
    pub fn set(&self, levels: &[f32; 5], time: Duration) -> Result<()> {
        let c = self.props.Compositor()?;
        for (n, v) in BAR.iter().zip(levels) {
            let a = c.CreateScalarKeyFrameAnimation()?;
            a.InsertKeyFrameWithEasingFunction(1.0, v.clamp(0.0, 1.0), &c.CreateLinearEasingFunction()?)?;
            a.SetDuration(span(time))?;
            self.props.StartAnimation(n, &a)?;
        }
        Ok(())
    }
}

/// A line of text too long for its place, passing by with soft edges.
pub struct Marquee {
    pub visual: SpriteVisual,
    _text: Layer,
    _mask: Layer,
}
impl Marquee {
    pub fn new(gfx: &Rc<Gfx>, r: Rect, scale: f32, text: &str, style: TextStyle) -> Result<Marquee> {
        let c = &gfx.compositor;
        // The edge on the left lies before the text, so its first letter is whole at rest.
        const SOFT: f32 = 8.0;
        let r = rect(r.x - SOFT * scale, r.y, r.w + SOFT * scale, r.h);
        let one = gfx.shared.measure(text, style.size, style.weight, None).0.ceil() + 36.0;
        let (w, h) = (r.w / scale, r.h / scale);
        let line = gfx.layer()?;
        line.paint(one + w, h, scale, |p| {
            p.text(text, rect(SOFT, 0.0, one, h), style);
            p.text(text, rect(SOFT + one, 0.0, one, h), style);
        })?;
        let mask = gfx.layer()?;
        mask.paint(w, h, scale, |p| {
            let white = Color::WHITE;
            p.fill_gradient(p.area(), 0.0, &[(0.0, white.alpha(0.0)), (SOFT / w, white), (0.9, white), (1.0, white.alpha(0.0))], true)
        })?;
        let b = c.CreateMaskBrush()?;
        b.SetSource(line.brush())?;
        b.SetMask(mask.brush())?;
        let visual = c.CreateSpriteVisual()?;
        visual.SetSize(v2(r.w, r.h))?;
        visual.SetOffset(v3(r.x, r.y))?;
        visual.SetBrush(&b)?;
        // Rest, pass by, rest again.
        let a = c.CreateScalarKeyFrameAnimation()?;
        let linear = c.CreateLinearEasingFunction()?;
        let (rest, go) = (3.0, one / 32.0);
        a.InsertKeyFrame(0.0, 0.0)?;
        a.InsertKeyFrame(rest / (rest + go), 0.0)?;
        a.InsertKeyFrameWithEasingFunction(1.0, -(one * scale).round(), &linear)?;
        a.SetDuration(span(Duration::from_secs_f32(rest + go)))?;
        a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
        line.brush().StartAnimation(h!("Offset.X"), &a)?;
        Ok(Marquee { visual, _text: line, _mask: mask })
    }
}

/// Let a strip of scrolled content fade out at the edges of its view instead of being cut off.
/// `scroller` moves the strips, `y` is the strip's place on it, `view` and `total` are heights.
pub fn soft_edges(gfx: &Gfx, strip: &Layer, scroller: &Visual, y: f32, view: f32, total: f32, soft: f32) -> Result<()> {
    let c = &gfx.compositor;
    let g = c.CreateLinearGradientBrush()?;
    g.SetMappingMode(CompositionMappingMode::Absolute)?;
    g.SetStartPoint(v2(0.0, 0.0))?;
    g.SetEndPoint(v2(0.0, view))?;
    let expr = |e: String| -> Result<ExpressionAnimation> {
        let e = c.CreateExpressionAnimationWithExpression(&HSTRING::from(e))?;
        e.SetReferenceParameter(h!("s"), scroller)?;
        Ok(e)
    };
    // Nothing fades at an end that has been reached.
    let top = format!("Clamp(-s.Offset.Y, 0, {soft}) / {view}");
    let bottom = format!("1 - Clamp({total} - {view} + s.Offset.Y, 0, {soft}) / {view}");
    for (a, at) in [(0.0, None), (1.0, Some(top)), (1.0, Some(bottom)), (0.0, None)] {
        let last = g.ColorStops()?.Size()? == 3;
        let s = c.CreateColorGradientStopWithOffsetAndColor(last as u8 as f32, ui_color(Color::WHITE.alpha(a)))?;
        if let Some(e) = at {
            s.StartAnimation(h!("Offset"), &expr(e)?)?;
        }
        g.ColorStops()?.Append(&s)?;
    }
    g.StartAnimation(h!("Offset"), &expr(format!("Vector2(0, -s.Offset.Y - {y})"))?)?;
    let b = c.CreateMaskBrush()?;
    b.SetSource(strip.brush())?;
    b.SetMask(&g)?;
    strip.visual.SetBrush(&b)
}

/// The blinking line in a text field.
pub struct Caret {
    pub visual: SpriteVisual,
}
impl Caret {
    pub fn new(gfx: &Gfx, col: Color) -> Result<Caret> {
        let visual = gfx.compositor.CreateSpriteVisual()?;
        visual.SetBrush(&gfx.compositor.CreateColorBrushWithColor(ui_color(col))?)?;
        Ok(Caret { visual })
    }
    /// Every move starts the blink over, so it is always visible while typing.
    pub fn place(&self, r: Rect) -> Result<()> {
        self.visual.SetOffset(v3(r.x.round(), r.y.round()))?;
        self.visual.SetSize(v2(r.w.max(1.0).round(), r.h.round()))?;
        let c = self.visual.Compositor()?;
        let a = c.CreateScalarKeyFrameAnimation()?;
        let step = c.CreateStepEasingFunctionWithStepCount(1)?;
        a.InsertKeyFrame(0.0, 1.0)?;
        a.InsertKeyFrameWithEasingFunction(0.5, 0.0, &step)?;
        a.InsertKeyFrameWithEasingFunction(1.0, 1.0, &step)?;
        a.SetDuration(span(Duration::from_millis(1060)))?;
        a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
        self.visual.StartAnimation(h!("Opacity"), &a)
    }
}

/// How far the pointer reaches: icons near it grow. One per bar.
pub struct Lens {
    pub props: CompositionPropertySet,
}
impl Lens {
    pub fn new(gfx: &Gfx) -> Result<Lens> {
        let props = gfx.compositor.CreatePropertySet()?;
        props.InsertScalar(h!("x"), 0.0)?;
        props.InsertScalar(h!("k"), 0.0)?;
        Ok(Lens { props })
    }
    /// Let a visual centred at `x` (in the lens' coordinates) grow up to `max` times.
    pub fn attach(&self, v: &Visual, reach: f32, max: f32) -> Result<()> {
        let c = v.Compositor()?;
        let near = "Max(0, 1 - Abs(t.Offset.X + t.Size.X / 2 - l.x) / r)";
        let e = c.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("Vector3(1 + l.k * m * {near} * {near} * (3 - 2 * {near}), 1 + l.k * m * {near} * {near} * (3 - 2 * {near}), 1)")))?;
        e.SetReferenceParameter(h!("l"), &self.props)?;
        e.SetReferenceParameter(h!("t"), v)?;
        e.SetScalarParameter(h!("r"), reach)?;
        e.SetScalarParameter(h!("m"), max - 1.0)?;
        v.StartAnimation(h!("Scale"), &e)
    }
    pub fn follow(&self, x: f32) -> Result<()> {
        self.props.InsertScalar(h!("x"), x)
    }
    /// Cosine wave magnification with analytical push-apart for macOS Dock style.
    /// `origin` is the outer visual whose `Offset.X` and `Size.X` define the resting slot;
    /// `v` is the inner holder that scales and shifts horizontally.
    pub fn attach_dock(&self, v: &Visual, origin: &Visual, reach: f32, max: f32, push: f32) -> Result<()> {
        let c = v.Compositor()?;
        let u_abs = "Clamp(Abs(t.Offset.X + t.Size.X / 2 - l.x) / r, 0, 1)";
        let s = format!("1 + l.k * m * (1 + Cos(3.1415927 * {u_abs})) * 0.5");
        let scale_expr = c.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("Vector3({s}, {s}, 1)")))?;
        scale_expr.SetReferenceParameter(h!("l"), &self.props)?;
        scale_expr.SetReferenceParameter(h!("t"), origin)?;
        scale_expr.SetScalarParameter(h!("r"), reach)?;
        scale_expr.SetScalarParameter(h!("m"), max - 1.0)?;
        v.StartAnimation(h!("Scale"), &scale_expr)?;

        let u_signed = "Clamp((t.Offset.X + t.Size.X / 2 - l.x) / r, -1, 1)";
        let shift_expr = c.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("l.k * p * ({u_signed} + Sin(3.1415927 * {u_signed}) / 3.1415927)")))?;
        shift_expr.SetReferenceParameter(h!("l"), &self.props)?;
        shift_expr.SetReferenceParameter(h!("t"), origin)?;
        shift_expr.SetScalarParameter(h!("r"), reach)?;
        shift_expr.SetScalarParameter(h!("p"), push)?;
        v.StartAnimation(h!("Offset.X"), &shift_expr)
    }
    /// Shift a companion visual (such as a running-app dot) horizontally by the same push-apart
    /// wave using its resting center `cx`.
    pub fn attach_shift(&self, v: &Visual, cx: f32, reach: f32, push: f32) -> Result<()> {
        let c = v.Compositor()?;
        let u_signed = "Clamp((cx - l.x) / r, -1, 1)";
        let shift_expr = c.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("l.k * p * ({u_signed} + Sin(3.1415927 * {u_signed}) / 3.1415927)")))?;
        shift_expr.SetReferenceParameter(h!("l"), &self.props)?;
        shift_expr.SetScalarParameter(h!("cx"), cx)?;
        shift_expr.SetScalarParameter(h!("r"), reach)?;
        shift_expr.SetScalarParameter(h!("p"), push)?;
        v.StartAnimation(h!("Offset.X"), &shift_expr)
    }
    /// 1 while the pointer is over the bar, 0 otherwise. The way in blooms a touch past its
    /// mark and settles — that overshoot is the Mac-like bounce the magnification is for, so it
    /// plays whatever the style; the way out only settles. With effects reduced there is nothing
    /// to watch.
    pub fn strength(&self, on: bool, motion: Motion) -> Result<()> {
        if motion.reduced {
            return put(&self.props, h!("k"), f32::from(on));
        }
        let c = self.props.Compositor()?;
        let (time, e) = if on { (motion.magnify_in(), bloom(&c)?) } else { (motion.popover(), ease(&c)?) };
        let a = c.CreateScalarKeyFrameAnimation()?;
        a.InsertKeyFrameWithEasingFunction(1.0, f32::from(on), &e)?;
        a.SetDuration(span(time))?;
        self.props.StartAnimation(h!("k"), &a)
    }
}

/// Two expressive eyes that drop down from the top pill when the camera is in use.
pub struct Eyes {
    pub visual: ContainerVisual,
}
impl Eyes {
    pub fn new(gfx: &Gfx, r: Rect, k: f32, reduced: bool) -> Result<Eyes> {
        let c = &gfx.compositor;
        let visual = c.CreateContainerVisual()?;
        visual.SetOffset(v3(r.x, r.y))?;
        visual.SetSize(v2(r.w, r.h))?;

        let (ew, eh, gap) = (17.0 * k, 21.0 * k, 10.0 * k);
        let (pw, gw) = (8.5 * k, 2.8 * k);
        let start_x = (r.w - (2.0 * ew + gap)) / 2.0;
        let start_y = (r.h - eh) / 2.0;

        let white = c.CreateColorBrushWithColor(ui_color(Color::WHITE.alpha(0.95)))?;
        let dark = c.CreateColorBrushWithColor(ui_color(Color { r: 0.08, g: 0.10, b: 0.14, a: 1.0 }))?;
        let glint_brush = c.CreateColorBrushWithColor(ui_color(Color::WHITE))?;

        let kids = visual.Children()?;
        for i in 0..2 {
            let ex = start_x + i as f32 * (ew + gap);
            let eye = c.CreateContainerVisual()?;
            eye.SetOffset(v3(ex, start_y))?;
            eye.SetSize(v2(ew, eh))?;
            eye.SetCenterPoint(v3(ew / 2.0, eh / 2.0))?;

            let sclera = c.CreateShapeVisual()?;
            sclera.SetSize(v2(ew, eh))?;
            let oval = c.CreateEllipseGeometry()?;
            oval.SetCenter(v2(ew / 2.0, eh / 2.0))?;
            oval.SetRadius(v2(ew / 2.0, eh / 2.0))?;
            let s = c.CreateSpriteShapeWithGeometry(&oval)?;
            s.SetFillBrush(&white)?;
            sclera.Shapes()?.Append(&s)?;
            eye.Children()?.InsertAtTop(&sclera)?;

            let pupil = c.CreateContainerVisual()?;
            pupil.SetOffset(v3(ew / 2.0, eh / 2.0))?;
            pupil.SetSize(v2(0.0, 0.0))?;
            let pvis = c.CreateShapeVisual()?;
            pvis.SetOffset(v3(-pw / 2.0, -pw / 2.0))?;
            pvis.SetSize(v2(pw, pw))?;
            let pgeo = c.CreateEllipseGeometry()?;
            pgeo.SetCenter(v2(pw / 2.0, pw / 2.0))?;
            pgeo.SetRadius(v2(pw / 2.0, pw / 2.0))?;
            let pshape = c.CreateSpriteShapeWithGeometry(&pgeo)?;
            pshape.SetFillBrush(&dark)?;
            pvis.Shapes()?.Append(&pshape)?;

            let ggeo = c.CreateEllipseGeometry()?;
            ggeo.SetCenter(v2(pw / 2.0 - pw * 0.18, pw / 2.0 - pw * 0.20))?;
            ggeo.SetRadius(v2(gw / 2.0, gw / 2.0))?;
            let gshape = c.CreateSpriteShapeWithGeometry(&ggeo)?;
            gshape.SetFillBrush(&glint_brush)?;
            pvis.Shapes()?.Append(&gshape)?;
            pupil.Children()?.InsertAtTop(&pvis)?;
            eye.Children()?.InsertAtTop(&pupil)?;
            kids.InsertAtTop(&eye)?;

            if !reduced {
                let blink = c.CreateScalarKeyFrameAnimation()?;
                for (t, v) in [(0.0, 1.0), (0.42, 1.0), (0.445, 0.08), (0.47, 1.0), (0.86, 1.0), (0.88, 0.08), (0.905, 1.0), (0.93, 0.08), (0.955, 1.0), (1.0, 1.0)] {
                    blink.InsertKeyFrame(t, v)?;
                }
                blink.SetDuration(span(Duration::from_millis(6200)))?;
                blink.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
                eye.StartAnimation(h!("Scale.Y"), &blink)?;

                let smooth = ease(c)?;
                let look_x = c.CreateScalarKeyFrameAnimation()?;
                for (t, v) in [(0.0, 0.0), (0.15, -3.2 * k), (0.32, -3.2 * k), (0.50, 3.4 * k), (0.68, 3.4 * k), (0.82, 0.0), (1.0, 0.0)] {
                    look_x.InsertKeyFrameWithEasingFunction(t, v, &smooth)?;
                }
                look_x.SetDuration(span(Duration::from_millis(5400)))?;
                look_x.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
                pupil.StartAnimation(h!("Offset.X"), &look_x)?;

                let look_y = c.CreateScalarKeyFrameAnimation()?;
                for (t, v) in [(0.0, 0.0), (0.15, -k), (0.32, 1.2 * k), (0.50, -0.8 * k), (0.68, 1.4 * k), (0.82, 0.0), (1.0, 0.0)] {
                    look_y.InsertKeyFrameWithEasingFunction(t, v, &smooth)?;
                }
                look_y.SetDuration(span(Duration::from_millis(5400)))?;
                look_y.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
                pupil.StartAnimation(h!("Offset.Y"), &look_y)?;
            }
        }

        if !reduced {
            let e = ease(c)?;
            let drop = c.CreateScalarKeyFrameAnimation()?;
            drop.InsertKeyFrame(0.0, r.y - 24.0 * k)?;
            drop.InsertKeyFrameWithEasingFunction(1.0, r.y, &e)?;
            drop.SetDuration(span(Duration::from_millis(260)))?;
            visual.StartAnimation(h!("Offset.Y"), &drop)?;
            fade(&visual, Some(0.0), 1.0, Duration::from_millis(260), Duration::ZERO)?;
        }

        Ok(Eyes { visual })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_motion::{Speed, Style};
    use windows::Win32::System::WinRT::{CreateDispatcherQueueController, DispatcherQueueOptions, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT};

    /// The compositor wants a dispatcher queue on this thread, as the shell gives it one before
    /// it builds a `Gfx`. The controller must outlive everything built on the queue.
    fn queue() -> windows::System::DispatcherQueueController {
        unsafe {
            CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: std::mem::size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })
                .expect("dispatcher queue")
        }
    }
    fn motion(style: Style, speed: Speed) -> Motion {
        Motion { style, speed, reduced: false }
    }

    /// Every path of `strength` must succeed. The shell throws errors away, so a failure here
    /// freezes the lens at zero: no magnification at all, silently.
    #[test]
    fn strength_succeeds_on_every_path() {
        let _q = queue();
        let gfx = Gfx::new().unwrap();
        let lens = Lens::new(&gfx).unwrap();
        let reduced = Motion { style: Style::Springy, speed: Speed::Normal, reduced: true };
        for (what, on, m) in [
            ("calm enter", true, motion(Style::Calm, Speed::Relaxed)),
            ("calm exit", false, motion(Style::Calm, Speed::Relaxed)),
            ("springy enter", true, motion(Style::Springy, Speed::Normal)),
            ("springy exit", false, motion(Style::Springy, Speed::Normal)),
            ("reduced enter", true, reduced),
            ("reduced exit", false, reduced),
        ] {
            lens.strength(on, m).unwrap_or_else(|e| panic!("{what}: {e}"));
        }
    }

    /// The magnification expression must be accepted by the compositor. `attach` is the only place
    /// the scale expression is built, and the shell throws its errors away — were the expression
    /// rejected, an icon would simply never grow, with nothing left to say why. A headless
    /// compositor cannot tick the animation, so this only proves the expression and its references
    /// parse and start; whether the bloom then looks right is for the live app to say.
    #[test]
    fn attach_is_accepted_by_the_compositor() {
        let _q = queue();
        let gfx = Gfx::new().unwrap();
        let lens = Lens::new(&gfx).unwrap();
        let holder = gfx.compositor.CreateContainerVisual().unwrap();
        holder.SetSize(Vector2 { X: 40.0, Y: 40.0 }).unwrap();
        let v: Visual = holder.cast().unwrap();
        lens.attach(&v, 92.0, 1.55).unwrap_or_else(|e| panic!("attach: {e}"));
        // The pointer position feeds the same expression; it must take too.
        lens.follow(19.0).unwrap();
    }

    #[test]
    fn attach_dock_is_accepted_by_the_compositor() {
        let _q = queue();
        let gfx = Gfx::new().unwrap();
        let lens = Lens::new(&gfx).unwrap();
        let outer = gfx.compositor.CreateContainerVisual().unwrap();
        outer.SetSize(Vector2 { X: 40.0, Y: 40.0 }).unwrap();
        let holder = gfx.compositor.CreateContainerVisual().unwrap();
        holder.SetSize(Vector2 { X: 40.0, Y: 40.0 }).unwrap();
        let v: Visual = holder.cast().unwrap();
        let origin: Visual = outer.cast().unwrap();
        lens.attach_dock(&v, &origin, 126.0, 1.7, 20.93).unwrap_or_else(|e| panic!("attach_dock: {e}"));
        lens.follow(42.0).unwrap();
    }

    #[test]
    fn attach_shift_is_accepted_by_the_compositor() {
        let _q = queue();
        let gfx = Gfx::new().unwrap();
        let lens = Lens::new(&gfx).unwrap();
        let dot = gfx.compositor.CreateShapeVisual().unwrap();
        dot.SetSize(Vector2 { X: 4.0, Y: 4.0 }).unwrap();
        let v: Visual = dot.cast().unwrap();
        lens.attach_shift(&v, 60.0, 126.0, 20.93).unwrap_or_else(|e| panic!("attach_shift: {e}"));
        lens.follow(42.0).unwrap();
    }

    #[test]
    fn eyes_are_accepted_by_the_compositor() {
        let _q = queue();
        let gfx = Gfx::new().unwrap();
        let _eyes = Eyes::new(&gfx, rect(0.0, 0.0, 120.0, 36.0), 1.0, false).unwrap_or_else(|e| panic!("eyes: {e}"));
    }
}
