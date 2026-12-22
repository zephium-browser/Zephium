//! Making it yours: colour, letters, shape and room. The window itself is the
//! preview, so everything here takes effect as it is moved. Whatever is
//! chosen, the recipe keeps every word readable.

use super::*;
use zephium_ui::parts::{Segment, Segmented, Slider, Swatch};
use zephium_ui::recipe::*;

/// How many colours a strip stops at. Each stop is kept, so there are few.
const HUES: usize = 37;
const DEPTHS: usize = 9;

/// A look nobody chose: any colours, any shape. What helps somebody read or
/// see is theirs and stays.
fn surprise(now: Recipe) -> Recipe {
    use std::hash::BuildHasher as _;
    let dice = |of: usize| {
        let thrown = std::hash::RandomState::new().hash_one(0_u8);
        (thrown % of as u64) as usize
    };
    let accent = dice(Accent::ALL.len() + 3);
    Recipe {
        tint: Some([(dice(36) * 10) as u16, (dice(6) * 12) as u16]),
        accent: Accent::ALL.get(accent).copied().unwrap_or(now.accent),
        custom: (accent >= Accent::ALL.len()).then(|| hue_accent(dice(36) as f32 / 36.)),
        corners: Corners::ALL[dice(Corners::ALL.len())],
        pattern: Pattern::ALL[dice(Pattern::ALL.len())],
        ..now
    }
}

/// An accent of this hue, as strong as those that are ready.
fn hue_accent(hue: f32) -> [u8; 3] {
    let c = gpui::hsla(hue.min(0.999), 0.62, 0.5, 1.).to_rgb();
    [c.r, c.g, c.b].map(|part| (part * 255.).round() as u8)
}

fn hue_of([r, g, b]: [u8; 3]) -> f32 {
    gpui::Hsla::from(gpui::rgb(u32::from_be_bytes([0, r, g, b]))).h
}

fn strip(saturation: f32, lightness: f32) -> Vec<gpui::Hsla> {
    let steps = 12;
    (0..=steps)
        .map(|i| gpui::hsla(i as f32 / steps as f32 * 0.999, saturation, lightness, 1.))
        .collect()
}

impl Shell {
    /// Looks nobody pressed together, for the pictures.
    #[cfg(test)]
    pub(in crate::shell) fn try_look(&mut self, look: Recipe, cx: &mut Context<Self>) {
        self.adjust(cx, |recipe| *recipe = look);
    }

    pub(super) fn surprise(&mut self, cx: &mut Context<Self>) {
        self.adjust(cx, |recipe| *recipe = surprise(*recipe));
    }

    fn slider(
        &self,
        name: &'static str,
        at: f32,
        stops: usize,
        cx: &Context<Self>,
        edit: impl Fn(&mut Recipe, f32) + 'static,
    ) -> Slider {
        let shell = cx.weak_entity();
        let now = (at * (stops - 1) as f32).round();
        Slider::new(name, name, at)
            .stops(stops)
            .width(size::kept() * 1.7)
            .on_change(move |to, _, cx| {
                if (to * (stops - 1) as f32).round() != now {
                    let _ = shell.update(cx, |this, cx| this.adjust(cx, |recipe| edit(recipe, to)));
                }
            })
    }

    pub(super) fn colour_rows(
        &mut self,
        now: Recipe,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Row> {
        let look = cx.look();
        let dark = look.is_dark();
        let [hue, depth] = now.ground();
        let ground = self
            .slider("Background", hue as f32 / 360., HUES, cx, |recipe, to| {
                let [_, depth] = recipe.ground();
                // Moving the colour of plain grey gives it some.
                let depth = if depth == 0 { 48 } else { depth };
                recipe.tint = Some([(to * 360.).round() as u16 % 360, depth]);
            })
            .through(strip(0.45, if dark { 0.4 } else { 0.72 }));
        let much = |depth: f32| {
            let hue = hue as f32 / 360.;
            if dark {
                gpui::hsla(hue, depth * 0.5, 0.35, 1.)
            } else {
                gpui::hsla(hue, depth * 0.5, 0.75, 1.)
            }
        };
        let strength = self
            .slider("Strength", depth as f32 / 100., DEPTHS, cx, |recipe, to| {
                let [hue, _] = recipe.ground();
                recipe.tint = Some([hue, (to * 100.).round() as u16]);
            })
            .through(vec![much(0.), much(1.)]);

        let swatches = Accent::ALL.iter().map(|&accent| {
            Swatch::new(
                accent,
                now.accent == accent && now.custom.is_none(),
                act(cx, move |this, _, cx| {
                    this.everyday.settings.own_accent = false;
                    this.adjust(cx, |recipe| {
                        recipe.accent = accent;
                        recipe.custom = None;
                    });
                }),
            )
        });
        let own = now.custom.is_some() || self.everyday.settings.own_accent;
        let more = Button::icon("own-accent", Sign::Add, "Any other colour")
            .size(ButtonSize::Small)
            .on_press(act(cx, |this, _, cx| {
                this.everyday.settings.own_accent = true;
                cx.notify()
            }));
        let swatches = div()
            .flex()
            .items_center()
            .gap(space::s8())
            .children(swatches)
            .when(!own, |el| el.child(more));
        let any = self
            .slider(
                "Any accent",
                now.custom.map_or(0., hue_of),
                HUES,
                cx,
                |recipe, to| recipe.custom = Some(hue_accent(to)),
            )
            .through(strip(0.62, 0.55))
            .width(size::kept() * 2.6);
        let code = now
            .custom
            .map(|[r, g, b]| format!("#{r:02X}{g:02X}{b:02X}"))
            .unwrap_or_default();
        let code = self.typed(
            "accent-code",
            "#54806A",
            code,
            |this, words, cx| {
                if words.is_empty() {
                    return false;
                }
                let hex = words.strip_prefix('#').unwrap_or(&words);
                match (hex.len(), u32::from_str_radix(hex, 16)) {
                    (6, Ok(value)) if hex.is_ascii() => {
                        let [_, r, g, b] = value.to_be_bytes();
                        this.adjust(cx, |recipe| recipe.custom = Some([r, g, b]));
                    }
                    _ => this.notice("Use six digits, like #54806A.", cx),
                }
                false
            },
            window,
            cx,
        );
        let mut accent = SettingRow::new("accent", "Accent")
            .about("What is on, what you marked, and links.")
            .control(swatches);
        if own {
            accent = accent.under(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(space::s12())
                    .child(any)
                    .child(TextField::new(&code, "Colour code", size::kept())),
            );
        }
        vec![
            (
                "colour color background ground tint warmth warm cool neutral tone hue".into(),
                SettingRow::new("ground", "Background")
                    .about("The colour under everything.")
                    .control(ground)
                    .into_any_element(),
            ),
            (
                "colour color background ground strength saturation tint grey".into(),
                SettingRow::new("ground-strength", "Strength")
                    .about("From plain grey to clearly a colour.")
                    .control(strength)
                    .into_any_element(),
            ),
            (
                "accent colour color highlight any own hex code brand blue moss rust ocean honey graphite"
                    .into(),
                accent.into_any_element(),
            ),
            self.among(
                [
                    "Contrast",
                    "How far words and edges stand out.",
                    "accessibility high soft readable",
                ],
                Contrast::ALL.iter().map(|v| v.label()),
                now.contrast as usize,
                cx,
                |recipe, i| recipe.contrast = Contrast::ALL[i],
            ),
        ]
    }

    pub(super) fn shape_rows(&self, now: Recipe, cx: &Context<Self>) -> Vec<Row> {
        vec![
            self.among(
                ["Font", "", "font typeface type serif mono system geist"],
                Face::ALL.iter().map(|v| v.label()),
                now.face as usize,
                cx,
                |recipe, i| recipe.face = Face::ALL[i],
            ),
            self.among(
                ["Text size", "", "font type larger smaller"],
                Type::ALL.iter().map(|v| v.label()),
                now.text as usize,
                cx,
                |recipe, i| recipe.text = Type::ALL[i],
            ),
            self.among(
                ["Spacing", "", "density compact room"],
                Density::ALL.iter().map(|v| v.label()),
                now.density as usize,
                cx,
                |recipe, i| recipe.density = Density::ALL[i],
            ),
            self.among(
                ["Corners", "", "round radius square"],
                Corners::ALL.iter().map(|v| v.label()),
                now.corners as usize,
                cx,
                |recipe, i| recipe.corners = Corners::ALL[i],
            ),
        ]
    }

    pub(super) fn canvas_rows(&self, now: Recipe, cx: &Context<Self>) -> Vec<Row> {
        let patterns = Pattern::ALL.iter().map(|&pattern| {
            SceneCard::new(
                pattern.label(),
                Scene::Pattern(pattern),
                pattern.label(),
                pattern == now.pattern,
            )
            .on_press(act(cx, move |this, _, cx| {
                this.adjust(cx, |recipe| recipe.pattern = pattern)
            }))
        });
        vec![
            (
                "canvas pattern background dots grid plain".into(),
                SettingRow::new("pattern", "Canvas")
                    .under(div().flex().gap(space::s8()).children(patterns))
                    .into_any_element(),
            ),
            self.among(
                [
                    "Sidebar material",
                    "Blurred lets what is behind the window shine through.",
                    "sidebar material transparency blur solid glass",
                ],
                Material::ALL.iter().map(|v| v.label()),
                now.material as usize,
                cx,
                |recipe, i| recipe.material = Material::ALL[i],
            ),
        ]
    }

    /// One of a few that are all in sight.
    pub(super) fn among(
        &self,
        [name, about, words]: [&'static str; 3],
        of: impl Iterator<Item = &'static str>,
        now: usize,
        cx: &Context<Self>,
        edit: fn(&mut Recipe, usize),
    ) -> Row {
        let shell = cx.weak_entity();
        let names: Vec<_> = of.collect();
        let words = format!("{name} {words} {}", names.join(" ")).to_lowercase();
        let choice = Segmented::new(
            name,
            name,
            names.into_iter().map(Segment::new).collect(),
            now,
        )
        .on_change(move |i, _, cx| {
            let _ = shell.update(cx, |this, cx| this.adjust(cx, |recipe| edit(recipe, i)));
        });
        let mut row = SettingRow::new(format!("pick-{name}"), name).control(choice);
        if !about.is_empty() {
            row = row.about(about);
        }
        (words, row.into_any_element())
    }
}
