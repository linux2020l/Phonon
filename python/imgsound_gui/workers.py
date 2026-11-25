"""Run a slow function without freezing the window.

Qt redraws the window only while its event loop runs; a function that takes a
second (building a 40 s signal) would freeze it for that second. So it runs in
a plain Python thread, and the result comes back through a Qt signal: Qt
delivers a signal emitted from another thread into the GUI thread's event
loop, which is the only thread allowed to touch widgets.
"""

import threading
import traceback

from PySide6.QtCore import QObject, Signal


JOB_THREAD = "imgsound-job"     # thread name (tests wait for these to finish)


class Job(QObject):
    """job = Job(fn, args...); job.done.connect(...); job.failed.connect(...); job.start()

    For progress reports, fn may call job.report(anything) from its thread;
    each call arrives in the GUI thread as job.progress(anything)."""

    done = Signal(object)    # fn's return value
    failed = Signal(str)     # the error, as text
    progress = Signal(object)

    def report(self, item) -> None:
        self.progress.emit(item)

    def __init__(self, fn, *args, **kwargs):
        super().__init__()
        self._call = (fn, args, kwargs)

    def start(self) -> None:
        threading.Thread(target=self._run, daemon=True, name=JOB_THREAD).start()

    def _run(self) -> None:
        fn, args, kwargs = self._call
        try:
            result = fn(*args, **kwargs)
        except Exception as e:  # shown to the user instead of a silent dead thread
            self.failed.emit(f"{e}\n\n{traceback.format_exc(limit=4)}")
            return
        self.done.emit(result)
