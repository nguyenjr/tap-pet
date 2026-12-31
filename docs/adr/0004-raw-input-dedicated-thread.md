# Raw Input on a dedicated HWND_MESSAGE thread

Global keystroke and mouse-click counting uses Windows Raw Input (`WM_INPUT` with `RIDEV_INPUTSINK`) on a dedicated synchronous `HWND_MESSAGE` thread, discarding key codes, characters, and coordinates immediately in the callback and incrementing lock-free atomics. Raw Input was chosen over `SetWindowsHookEx` low-level hooks because it adds zero typing latency, works over elevated windows without UIPI hook drops, and cannot be silently unhooked by Windows under load.
