// PowerPoint's own table layout (see pptx_table_layout.rs for the rules).
// Every length is a number of points until something is placed.

// The shadow of `boxes` (x, y, w, h, opacity) and `rules` (horizontal or not,
// from, to, across, thickness, dash, cap, opacity), placed from the table's corner.
#let o2p-pptx-table-shadow(s, size, reach, boxes, rules) = {
  let (w, h) = size
  let (l, t, r, b) = reach
  // Scaled about a corner of the ruled outline, or its middle.
  let about(share, before, size, after) = if share == 0 { -before } else { (size + after) * share }
  let (ax, ay) = (about(s.ax, l, w, r), about(s.ay, t, h, b))
  let x(v) = ax + (v - ax) * s.sx + s.dx
  let y(v) = ay + (v - ay) * s.sy + s.dy
  let crisp = s.sigma == 0 and s.alpha == 1 and boxes.all(b => b.at(4) == 1) and rules.all(r => r.last() == 1)
  let corners(b) = (calc.min(x(b.at(0)), x(b.at(0) + b.at(2))), calc.min(y(b.at(1)), y(b.at(1) + b.at(3))),
    b.at(2) * calc.abs(s.sx), b.at(3) * calc.abs(s.sy))
  let ends(vertical, from, to, at) = if vertical { ((x(at), y(from)), (x(at), y(to))) } else { ((x(from), y(at)), (x(to), y(at))) }
  let across(vertical) = calc.abs(if vertical { s.sx } else { s.sy })
  let along(vertical) = calc.abs(if vertical { s.sy } else { s.sx })
  let dashes(dash, vertical) = if dash == none { none } else { dash.map(d => d / 1pt * along(vertical)) }
  if crisp {
    for box in boxes {
      let (x1, y1, width, height) = corners(box)
      place(top + left, dx: x1 * 1pt, dy: y1 * 1pt, rect(width: width * 1pt, height: height * 1pt, fill: s.paint, stroke: none))
    }
    for (vertical, from, to, at, thick, dash, cap, _) in rules {
      let ((x0, y0), (x1, y1)) = ends(vertical, from, to, at)
      let dash = dashes(dash, vertical)
      place(top + left, line(start: (x0 * 1pt, y0 * 1pt), end: (x1 * 1pt, y1 * 1pt),
        stroke: (paint: s.paint, thickness: thick * across(vertical) * 1pt, cap: cap, dash: if dash != none { dash.map(d => d * 1pt) })))
    }
  } else {
    let pad = 3 * s.sigma + 1
    let xs = (x(-l), x(w + r))
    let ys = (y(-t), y(h + b))
    let (x0, y0) = (calc.min(..xs) - pad, calc.min(..ys) - pad)
    let (width, height) = (calc.max(..xs) + pad - x0, calc.max(..ys) + pad - y0)
    // Typst writes a minus sign that SVG does not know.
    let str(v) = std.str(v).replace("\u{2212}", "-")
    let shapes = ""
    for box in boxes {
      let (x1, y1, width, height) = corners(box)
      shapes += "<rect x='" + str(x1 - x0) + "' y='" + str(y1 - y0) + "' width='" + str(width) + "' height='" + str(height) + "' fill-opacity='" + str(box.at(4)) + "'/>"
    }
    for (vertical, from, to, at, thick, dash, cap, alpha) in rules {
      let ((x1, y1), (x2, y2)) = ends(vertical, from, to, at)
      let dash = dashes(dash, vertical)
      shapes += "<path d='M" + str(x1 - x0) + " " + str(y1 - y0) + "L" + str(x2 - x0) + " " + str(y2 - y0) + "' stroke='" + s.soft + "' stroke-opacity='" + str(alpha) + "' stroke-width='" + str(thick * across(vertical)) + "' stroke-linecap='" + cap + "'"
      if dash != none { shapes += " stroke-dasharray='" + dash.map(str).join(" ") + "'" }
      shapes += "/>"
    }
    let size = "width='" + str(width) + "' height='" + str(height) + "'"
    let svg = "<svg xmlns='http://www.w3.org/2000/svg' " + size + " viewBox='0 0 " + str(width) + " " + str(height) + "'>"
    if s.sigma > 0 {
      svg += "<filter id='b' filterUnits='userSpaceOnUse' x='0' y='0' " + size + " color-interpolation-filters='sRGB'><feGaussianBlur stdDeviation='" + str(s.sigma) + "'/></filter>"
    }
    svg += "<g fill='" + s.soft + "' opacity='" + str(s.alpha) + "'" + if s.sigma > 0 { " filter='url(#b)'" } + ">" + shapes + "</g></svg>"
    place(top + left, dx: x0 * 1pt, dy: y0 * 1pt, image(bytes(svg), format: "svg", width: width * 1pt, height: height * 1pt))
  }
}

#let o2p-pptx-table(styles, cols, stated, background, shadow, cells, rules) = context {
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

  // One cell for the whole table, under the others.
  let cells-and-background = ((row: 0, col: 0, rows: stated.len(), cols: cols.len(), ..background),) + cells
  let rules = rules.map(((vertical, index, from, to, before, after, double, w, stroke, alpha)) => {
    let (across, along) = if vertical { (xs, ys) } else { (ys, xs) }
    (vertical, index, across.at(index), along.at(from) - before, along.at(to) + after, double, w, stroke, alpha)
  }).filter(r => r.at(4) > r.at(3))
  let ruled = rules.map(((vertical, index, at, start, end, double, w, stroke, alpha)) => {
    // A double line is two lines of a third with a gap of a third.
    if double { (at - w / 3, at + w / 3) } else { (at,) }.map(at => (vertical, start, end, at, stroke, alpha))
  }).join(default: ())

  if shadow != none {
    let boxes = cells-and-background.filter(c => c.fill != none or c.picture != none).map(c => {
      let (x, y) = (xs.at(c.col), ys.at(c.row))
      (x, y, xs.at(c.col + c.cols) - x, ys.at(c.row + c.rows) - y, c.alpha)
    })
    let outline(vertical, index) = rules.filter(r => r.at(0) == vertical and r.at(1) == index).map(r => r.at(6) / 2)
    let reach = ((true, 0), (false, 0), (true, cols.len()), (false, stated.len())).map(((v, i)) => calc.max(0, ..outline(v, i)))
    let lines = ruled.map(((vertical, start, end, at, stroke, alpha)) => (vertical, start, end, at, stroke.thickness / 1pt, stroke.dash, stroke.cap, alpha))
    if boxes.len() + lines.len() > 0 {
      o2p-pptx-table-shadow(shadow, (xs.last(), ys.last()), reach, boxes, lines)
    }
  }
  for c in cells-and-background {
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

  for (vertical, start, end, at, stroke, _) in ruled {
    let point(t) = if vertical { (at * 1pt, t * 1pt) } else { (t * 1pt, at * 1pt) }
    place(top + left, line(start: point(start), end: point(end), stroke: stroke))
  }

  for c in cells {
    let (x1, x2, y1, y2) = (xs.at(c.col), xs.at(c.col + c.cols), ys.at(c.row), ys.at(c.row + c.rows))
    for (rises, stroke) in c.diagonals {
      let (from, to) = if rises { (y2, y1) } else { (y1, y2) }
      place(top + left, line(start: (x1 * 1pt, from * 1pt), end: (x2 * 1pt, to * 1pt), stroke: stroke))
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
