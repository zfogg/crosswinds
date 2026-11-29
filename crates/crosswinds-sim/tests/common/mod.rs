use std::sync::LazyLock;

use crosswinds_sim::Terrain;

pub fn arena() -> &'static Terrain {
    static MAP: LazyLock<Terrain> = LazyLock::new(|| {
        Terrain::from_ron(include_str!("../../testdata/combat_arena.ron"))
            .expect("combat arena fixture must load")
    });
    &MAP
}
