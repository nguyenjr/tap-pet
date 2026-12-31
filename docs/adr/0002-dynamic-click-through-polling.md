# Dynamic click-through via 20–30 Hz cursor polling

The Overlay window stays click-through (`WS_EX_TRANSPARENT`) by default, and a 20–30 Hz Rust cursor-polling loop toggles `WS_EX_TRANSPARENT` off only while the cursor is inside a frontend-registered interactive bounding box (`HitRect`). Polling in Rust avoids spawning multiple heavy WebView2 windows for individual notification cards or loot chests, and works around WebView2's inability to natively pass clicks through transparent regions.
