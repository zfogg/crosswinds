# Crosswinds patch

This is the crates.io `bevy_render` 0.20.1 source under its original MIT or Apache-2.0 licenses. The local change adds `PipelineCache::set_persistent_cache` and passes the optional wgpu cache to render, compute, and mesh pipeline descriptors. Review or remove this patch when upgrading Bevy or when upstream exposes persistent pipeline caches.

The screenshot readback path also stops processing when its receiver closes and treats a send racing with shutdown as normal.
