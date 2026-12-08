use bevy::{
    asset::RenderAssetUsages,
    image::ImageSampler,
    picking::Pickable,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use std::collections::HashMap;

#[derive(Component)]
pub(crate) struct PlayerAvatar {
    tag: String,
    resolution: u32,
    /// An equipped icon can supply an asset while retaining the generated fallback.
    equipped: Option<Handle<Image>>,
}

impl PlayerAvatar {
    pub(crate) fn icon(tag: &str, size: f32) -> impl Bundle {
        (
            Self {
                tag: tag.to_owned(),
                resolution: if size > 48.0 { 256 } else { 128 },
                equipped: None,
            },
            ImageNode::default(),
            Pickable::IGNORE,
            Node {
                width: Val::Px(size),
                height: Val::Px(size),
                flex_shrink: 0.0,
                border_radius: BorderRadius::all(Val::Px(size * 0.22)),
                ..default()
            },
        )
    }
}

pub(crate) fn resolve(
    images: Option<ResMut<Assets<Image>>>,
    mut avatars: Query<(&PlayerAvatar, &mut ImageNode), Changed<PlayerAvatar>>,
    mut cache: Local<HashMap<(String, u32), Handle<Image>>>,
) {
    let Some(mut images) = images else { return };
    for (avatar, mut image) in &mut avatars {
        if let Some(equipped) = &avatar.equipped {
            image.image = equipped.clone();
            continue;
        }
        let side = avatar.resolution;
        let key = (avatar.tag.clone(), side);
        if cache.len() >= 384 && !cache.contains_key(&key) {
            cache.clear();
        }
        let handle = cache.entry(key).or_insert_with(|| {
            let pixels = crosswinds_protocol::player_icon::generated_rgba(&avatar.tag, side, side)
                .expect("the fixed UI icon dimensions are nonzero");
            let mut icon = Image::new(
                Extent3d {
                    width: side,
                    height: side,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                pixels,
                TextureFormat::Rgba8UnormSrgb,
                RenderAssetUsages::RENDER_WORLD,
            );
            icon.sampler = ImageSampler::nearest();
            images.add(icon)
        });
        image.image = handle.clone();
    }
}
