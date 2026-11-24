"""Packet map: one row per object (the picture, a tile, the preview), one cell
per packet: first the K source packets, then (after a small gap) the repair
packets. The cell's state is drawn as its colour:

    pending   not sent / not received yet      grey, outlined in the row colour
    sent      sent (TX) / received intact (RX)  filled in the row colour
    on_air    being sent right now (TX)         orange
    failed    codeword received but not decodable (RX)   red

A receiver needs ANY K packets of an object (fountain code), so a row is
complete as soon as K of its cells are filled, whichever they are. The label
counts filled cells / cells in the row.
Hovering over a cell shows what it is.
"""

from PySide6.QtCore import QRect, Qt
from PySide6.QtGui import QColor, QPainter, QPen
from PySide6.QtWidgets import QToolTip, QWidget

CELL, GAP, LABEL_W, ROW_GAP = 12, 2, 120, 8
ROW_COLORS = ["#2a78d6", "#1baf7a", "#eb6834", "#8a5cd6", "#d6a12a", "#d65c8a",
              "#2ab3d6", "#6b8f2a"]
STATE_FILL = {"on_air": QColor("#ff9d00"), "failed": QColor("#e03030")}
PENDING_FILL = QColor("#e6e6e6")


class PacketMap(QWidget):
    def __init__(self, parent=None):
        super().__init__(parent)
        self.setMouseTracking(True)       # tooltips without a click
        self._rows = []                   # (obj, label, k, n)
        self._state = {}                  # (obj, esi) -> state
        self._info = {}                   # (obj, esi) -> extra tooltip text
        self._cells = []                  # (QRect, obj, esi), filled while painting

    def set_rows(self, rows: list[tuple[int, str, int, int]]) -> None:
        """rows: (object number, label, K source packets, packets in total)."""
        self._rows = rows
        self._state, self._info = {}, {}
        self.updateGeometry()
        self.update()

    def set_state(self, state: dict, info: dict | None = None) -> None:
        self._state = state
        if info is not None:
            self._info = info
        self.update()

    # --- layout: cells wrap to the widget's width -----------------------------
    def _per_line(self) -> int:
        return max(8, (self.width() - LABEL_W - 4) // (CELL + GAP))

    def _row_lines(self, k: int, n: int) -> int:
        return -(-(n + 1) // self._per_line())        # +1: the gap after the sources

    def sizeHint(self):
        from PySide6.QtCore import QSize
        return QSize(600, self.heightForWidth(600))

    def hasHeightForWidth(self) -> bool:
        return True

    def heightForWidth(self, w: int) -> int:
        if not self._rows:
            return 40
        return sum(self._row_lines(k, n) * (CELL + GAP) + ROW_GAP
                   for _, _, k, n in self._rows) + 4

    def resizeEvent(self, event):
        self.setMinimumHeight(self.heightForWidth(self.width()))
        super().resizeEvent(event)

    def paintEvent(self, event):
        p = QPainter(self)
        self._cells = []
        if not self._rows:
            p.drawText(self.rect(), Qt.AlignCenter, "no picture yet")
            return
        per_line, y = self._per_line(), 2
        for r, (obj, label, k, n) in enumerate(self._rows):
            color = QColor(ROW_COLORS[r % len(ROW_COLORS)])
            sent = sum(1 for e in range(n) if self._state.get((obj, e)) == "sent")
            p.setPen(self.palette().text().color())   # readable in light and dark themes
            p.drawText(QRect(2, y, LABEL_W - 6, CELL + GAP), Qt.AlignLeft | Qt.AlignVCenter,
                       f"{label}  {sent}/{n}")
            for esi in range(n):
                slot = esi + (1 if esi >= k else 0)   # one empty slot between source and repair
                x = LABEL_W + (slot % per_line) * (CELL + GAP)
                yy = y + (slot // per_line) * (CELL + GAP)
                rect = QRect(x, yy, CELL, CELL)
                state = self._state.get((obj, esi), "pending")
                fill = STATE_FILL.get(state, color if state == "sent" else PENDING_FILL)
                if state == "sent" and esi >= k:
                    fill = fill.lighter(140)            # repair packets: lighter shade
                p.fillRect(rect, fill)
                p.setPen(QPen(color, 1))
                p.drawRect(rect.adjusted(0, 0, -1, -1))
                self._cells.append((rect, obj, esi))
            y += self._row_lines(k, n) * (CELL + GAP) + ROW_GAP

    def mouseMoveEvent(self, event):
        pt = event.position().toPoint()
        for rect, obj, esi in self._cells:
            if rect.contains(pt):
                k = next(k for o, _, k, _ in self._rows if o == obj)
                kind = "source" if esi < k else "repair"
                text = (f"object {obj}, packet {esi} ({kind})\n"
                        f"state: {self._state.get((obj, esi), 'pending')}")
                extra = self._info.get((obj, esi))
                QToolTip.showText(event.globalPosition().toPoint(),
                                  text + (f"\n{extra}" if extra else ""), self)
                return
        QToolTip.hideText()
