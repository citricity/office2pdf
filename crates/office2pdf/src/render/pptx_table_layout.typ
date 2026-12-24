// PowerPoint's own table layout (see pptx_table_layout.rs for the rules).
// Every length is a number of points until something is placed.
#let o2p-pptx-table(styles, cols, stated, background, cells, rules) = context {
  let xs = (0,)
  for c in cols { xs.push(xs.last() + c) }

  // A row grows to its texts, the last row of a span to what the span lacks.
  let heights = stated
  let texts = ()
  let ends = stated.map(_ => ())
  for (n, c) in cells.enumerate() {
    let lines = if c.turn == 0 { o2p-pptx-lines(styles, c.w, c.paras, c.wrap) } else { none }
    texts.push(lines)
    if lines != none {
      ends.at(c.row + c.rows - 1).push((c.row, o2p-pptx-height(lines) + c.pad))
    }
  }
  for (r, needs) in ends.enumerate() {
    for (first, need) in needs {
      let above = heights.slice(first, r).sum(default: 0)
      heights.at(r) = calc.max(heights.at(r), need - above)
    }
  }
  let ys = (0,)
  for h in heights { ys.push(ys.last() + h) }

  if background != none {
    place(top + left, rect(width: xs.last() * 1pt, height: ys.last() * 1pt, fill: background, stroke: none))
  }
  for c in cells {
    if c.fill == none and c.picture == none { continue }
    let x = xs.at(c.col)
    let y = ys.at(c.row)
    let (w, h) = (xs.at(c.col + c.cols) - x, ys.at(c.row + c.rows) - y)
    if c.fill != none {
      place(top + left, dx: x * 1pt, dy: y * 1pt, rect(width: w * 1pt, height: h * 1pt, fill: c.fill, stroke: none))
    }
    if c.picture != none and w > 0 and h > 0 and c.picture.w > 0% and c.picture.h > 0% {
      let p = c.picture
      place(top + left, dx: x * 1pt, dy: y * 1pt, box(width: w * 1pt, height: h * 1pt, clip: true,
        place(top + left, dx: p.x, dy: p.y, image(p.path, width: p.w, height: p.h, fit: "stretch"))))
    }
  }

  for (vertical, index, from, to, before, after, double, w, stroke) in rules {
    let (across, along) = if vertical { (xs, ys) } else { (ys, xs) }
    let at = across.at(index)
    let start = along.at(from) - before
    let end = along.at(to) + after
    if end <= start { continue }
    // A double line is two lines of a third with a gap of a third.
    for at in if double { (at - w / 3, at + w / 3) } else { (at,) } {
      let point(t) = if vertical { (at * 1pt, t * 1pt) } else { (t * 1pt, at * 1pt) }
      place(top + left, line(start: point(start), end: point(end), stroke: stroke))
    }
  }

  for (n, c) in cells.enumerate() {
    let x = xs.at(c.col)
    let y = ys.at(c.row)
    let h = ys.at(c.row + c.rows) - y - c.pad
    let body(w, h, lines) = o2p-pptx-place(styles, w, h, lines, anchor: c.anchor, center: c.center, wrap: c.wrap)
    if c.turn == 0 {
      place(top + left, dx: (x + c.left) * 1pt, dy: (y + c.top) * 1pt, body(c.w, h, texts.at(n)))
    } else {
      let h = calc.max(h, 0)
      let lines = o2p-pptx-lines(styles, h, c.paras, c.wrap)
      let (dx, dy) = if c.turn == 90 { (c.left + c.w, c.top) } else { (c.left, c.top + h) }
      place(top + left, dx: (x + dx) * 1pt, dy: (y + dy) * 1pt,
        rotate(c.turn * 1deg, origin: top + left, box(width: 0pt, height: 0pt, body(h, c.w, lines))))
    }
  }
}
