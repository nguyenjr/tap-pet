# Rust-authoritative 2 Hz simulation with 60 fps Canvas 2D interpolation

The Idle RPG combat loop, Wave progression, loot drops, and database writes run authoritatively at 2 Hz in Rust, emitting compact state diffs to the TypeScript frontend for 60 fps Canvas 2D interpolation. Keeping simulation in Rust instead of TypeScript ensures progression continues accurately when the Overlay is hidden (and WebView2 `requestAnimationFrame` is paused) and keeps persistence on a single authoritative side of the IPC boundary.
