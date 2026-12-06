use bevy::asset::io::embedded::EmbeddedAssetRegistry;
use bevy::{
    prelude::*,
    text::{FontSize, FontWeight},
};
use std::path::{Path, PathBuf};

pub(crate) const INK: Color = Color::srgb(0.105, 0.09, 0.16);
pub(crate) const PANEL: Color = Color::srgb(0.105, 0.105, 0.17);
pub(crate) const SURFACE: Color = Color::srgb(0.18, 0.17, 0.25);
pub(crate) const SURFACE_HOVER: Color = Color::srgb(0.26, 0.23, 0.34);
pub(crate) const CREAM: Color = Color::srgb(1.0, 0.96, 0.89);
pub(crate) const MUTED: Color = Color::srgb(0.79, 0.77, 0.86);
pub(crate) const PINK: Color = Color::srgb(1.0, 0.72, 0.82);
pub(crate) const PINK_HOVER: Color = Color::srgb(1.0, 0.84, 0.9);
pub(crate) const MINT: Color = Color::srgb(0.69, 0.94, 0.83);
pub(crate) const PEACH: Color = Color::srgb(1.0, 0.79, 0.67);
pub(crate) const RULE: Color = Color::srgb(0.36, 0.32, 0.42);

#[derive(Resource)]
struct InterfaceFont(Handle<Font>);

pub(crate) struct InterfaceStyle;

impl Plugin for InterfaceStyle {
    fn build(&self, app: &mut App) {
        if let Some(mut fonts) = app.world_mut().get_resource_mut::<Assets<Font>>() {
            let font = Font::from_bytes(
                include_bytes!("../../../assets/fonts/bricolage-grotesque.ttf").to_vec(),
            );
            let font = fonts.add(font);
            app.insert_resource(InterfaceFont(font))
                .add_systems(PostUpdate, apply_font.before(bevy::ui::UiSystems::Prepare));
        }
        if let Some(registry) = app.world().get_resource::<EmbeddedAssetRegistry>() {
            for (path, bytes) in [
                (
                    "heroes/brann-portrait.png",
                    include_bytes!("../../../assets/heroes/brann-portrait.png").as_slice(),
                ),
                (
                    "heroes/sable-portrait.png",
                    include_bytes!("../../../assets/heroes/sable-portrait.png").as_slice(),
                ),
                (
                    "heroes/ione-portrait.png",
                    include_bytes!("../../../assets/heroes/ione-portrait.png").as_slice(),
                ),
            ] {
                registry.insert_asset(PathBuf::new(), Path::new(path), bytes);
            }
        }
        app.add_systems(Update, crate::hero_picker::scroll_panels);
    }
}

fn apply_font(
    font: Res<InterfaceFont>,
    mut text: Query<&mut TextFont, (With<Text>, Added<TextFont>)>,
) {
    for mut text in &mut text {
        if text.font == Default::default() {
            text.font = font.0.clone().into();
        }
    }
}

pub(crate) fn text(size: f32) -> TextFont {
    TextFont::from_font_size(FontSize::Px(size))
}

pub(crate) fn heading(size: f32) -> TextFont {
    text(size).with_font_weight(FontWeight::BOLD)
}

pub(crate) fn control_color(primary: bool, active: bool) -> Color {
    match (primary, active) {
        (true, true) => PINK_HOVER,
        (true, false) => PINK,
        (false, true) => SURFACE_HOVER,
        (false, false) => SURFACE,
    }
}
