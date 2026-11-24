"""Desktop GUI for Image Over Sound (PySide6 / Qt).

The PC is the second station for tests until there is a second phone, and the
place where the Android app's screens are tried out first. Everything the
protocol does comes from the `imgsound` package; this package only shows it.

    main_window.py  the window with its tabs
    tx_tab.py       "Transmit": picture, every protocol setting, airtime, play / save
    packet_map.py   the packet map widget (which packets are sent / on air)
    audio.py        playback with an exact sample position, device list
    workers.py      run slow jobs (building the signal) off the GUI thread

Start it from python/:  python desktop.py
"""
