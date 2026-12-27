// PowerPoint's own line layout (see pptx_text_layout.rs for the rules).
// Every length is a number of points until a line is placed.

// An equation, in Cambria Math where it is installed.
#let o2p-pptx-math(it) = {
  set text(top-edge: 0pt, bottom-edge: 0pt)
  show math.equation: set text(font: ("Cambria Math", "New Computer Modern Math"))
  it
}

// How wide a formula is, and how far it reaches above and below its baseline.
// Needs a context.
#let o2p-math-extent(it) = {
  // Typst lets a formula reach into the leading, which there is none of where
  // the line is placed.
  let extent(it) = measure({
    set par(leading: 0pt)
    set text(top-edge: 0pt, bottom-edge: 0pt)
    it
  })
  let size = extent(it)
  let strut = 1000pt
  let below = calc.max(extent(box(height: strut) + it).height - strut, 0pt)
  (size.width, size.height - below, below)
}

// A matrix, or the rows of an equation array, which line up at their marks.
// A matrix keeps no more room than it fills, an array a little around it.
#let o2p-math-grid(align: center, rows) = context {
  let em = text.size
  let cells = rows.map(row => row.map(it => math.equation(math.inline(it))))
  let sizes = cells.map(row => row.map(o2p-math-extent))
  let columns = calc.max(0, ..rows.map(row => row.len()))
  if columns == 0 { return }
  let marked = align == left
  let widths = range(columns).map(c => calc.max(0pt, ..sizes.map(row => if c < row.len() { row.at(c).at(0) } else { 0pt })))
  let gap = if marked { 0pt } else { em }
  let ups = sizes.map(row => calc.max(0pt, ..row.map(size => size.at(1))))
  let downs = sizes.map(row => calc.max(0pt, ..row.map(size => size.at(2))))
  let baselines = (ups.first(),)
  for n in range(1, rows.len()) {
    baselines.push(baselines.last() + calc.max(1.1725 * em, downs.at(n - 1) + ups.at(n) + 0.15 * em))
  }
  let above = if marked { 0.236 * em } else { 0pt }
  let height = baselines.last() + downs.last() + 2 * above
  box(width: widths.sum() + gap * (columns - 1), height: height, baseline: height / 2 - 0.283 * em, {
    set text(top-edge: 0pt, bottom-edge: 0pt)
    for (n, row) in cells.enumerate() {
      let x = 0pt
      for (c, it) in row.enumerate() {
        let (width, up, _) = sizes.at(n).at(c)
        let free = widths.at(c) - width
        // Rows without a mark stand in the middle.
        let shift = if not marked or columns == 1 { free / 2 } else if calc.even(c) { free } else { 0pt }
        place(top + std.left, dx: x + shift, dy: above + baselines.at(n) - up, it)
        x += widths.at(c) + gap
      }
    }
  })
}

// PowerPoint prints on a grid of 600 dots an inch.
#let o2p-dot = 0.12
#let o2p-dots(length) = calc.round(length / o2p-dot) * o2p-dot

// The letters of a part of a line. An equation stands as one.
#let o2p-pptx-count(f) = if f.at(2).len() > 3 { 1 } else { f.at(1).clusters().len() }

// The lines of a text in columns `w` wide. Needs a context.
#let o2p-pptx-lines(styles, w, paras, wrap) = {
  // Letters keep to eighths of a point, spaced ones to the printer's dots.
  let snap(advance, st) = if st.t == 0 { calc.round(advance * 8) / 8 } else { calc.round(advance / o2p-dot) * o2p-dot }
  let eps = 0.02
  // Width of each item, and the tracking that sets its glyphs on the grid.
  let chars = (:)
  let widths = ()
  for p in paras {
    let row = ()
    for it in p.items {
      if it.at(0) == 2 or it.at(0) == 3 { row.push((0, 0)); continue }
      let st = styles.at(it.at(1))
      if it.at(0) == 5 {
        let (width, up, down) = o2p-math-extent((st.i)(o2p-pptx-math(it.at(2))))
        row.push((width / 1pt, 0, up / 1pt, down / 1pt))
        continue
      }
      let nominal = 0
      let snapped = 0
      let packed = 0
      let n = 0
      for c in it.at(2).clusters() {
        let key = str(it.at(1)) + c
        let a = chars.at(key, default: none)
        if a == none {
          a = if st.u { st.r } else { measure((st.i)(c)).width / 1pt }
          chars.insert(key, a)
        }
        nominal += a
        let b = snap(a * st.w, st)
        snapped += b
        packed += calc.max(b + st.t, 0)
        n += 1
      }
      if packed > snapped + n * st.t + 0.001 {
        // No spacing takes a letter back past where it starts.
        row.push((packed, st.t, true))
        continue
      }
      let kerned = if n > 1 and it.at(0) != 1 and not st.u {
        measure((st.i)(it.at(2))).width / 1pt - nominal - (n - 1) * st.t
      } else { 0 }
      if st.c and it.at(0) != 1 {
        // Joined letters are as wide as their word is.
        row.push((measure((st.i)(it.at(2))).width / 1pt + n * st.t, st.t))
        continue
      }
      row.push((snapped + kerned + n * st.t, st.t + (snapped - nominal) / calc.max(n, 1)))
    }
    // A single space is kerned with the letters beside it.
    for i in range(1, calc.max(p.items.len() - 1, 1)) {
      let (before, it, next) = p.items.slice(i - 1, i + 2)
      if it.at(0) != 1 or it.at(2) != " " or before.at(0) != 0 or next.at(0) != 0 { continue }
      let (s, st, blank) = (str(before.at(1)), styles.at(before.at(1)), styles.at(it.at(1)))
      // Typst trims East Asian marks that it measures alone.
      if next.at(1) != before.at(1) or st.u or st.c or st.e or it.at(5) { continue }
      if (st.z, st.a, st.t) != (blank.z, blank.a, blank.t) { continue }
      let (first, last) = (before.at(2).clusters().last(), next.at(2).clusters().first())
      let key = s + first + " " + last
      let kern = chars.at(key, default: none)
      if kern == none {
        let apart = chars.at(s + first) + chars.at(s + last) + chars.at(str(it.at(1)) + " ")
        // Letters drawn into one another have no width to measure.
        kern = if apart + 2 * st.t > 0 {
          let kern = measure((st.i)(first + " " + last)).width / 1pt - apart - 2 * st.t
          // More than that is no kerning, but a mark Typst trimmed.
          if calc.abs(kern) < 0.15 * st.z { kern } else { 0 }
        } else { 0 }
        chars.insert(key, kern)
      }
      row.at(i).at(0) += kern
    }
    widths.push(row)
  }

  let seg-x(kind, pos, prev, width) = if kind == 1 { calc.max(prev, pos - width / 2) } else if kind == 2 { calc.max(prev, pos - width) } else { pos }

  let lines = ()
  let after = 0
  for (pi, p) in paras.enumerate() {
    let items = p.items
    let ws = widths.at(pi)
    let of-before = lines.len()
    let limit = w - p.mr
    let natural = p.at("natural", default: false)
    // No indent starts a line outside its box.
    let first = calc.max(p.ml + p.ind, 0)
    let i = 0
    let marked = items.len() > 0 and items.first().at(0) == 4
    let gap-before = if pi > 0 { after + p.bef } else if p.outer { p.bef } else { 0 }
    after = p.aft

    let start = if marked { calc.min(p.ml, first) } else { first }
    let segs = ()
    let prev = start
    let kind = 0
    let pos = start
    let frags = ()
    let cur = 0
    let vis = 0
    let asc = 0
    let desc = 0
    // What the equations of the line reach.
    let tall = 0
    let deep = 0
    let size = 0
    let long-end = -1
    if marked {
      let s = items.first().at(1)
      segs.push((start, ((s, items.first().at(2), ws.first(), false, p.rtl),), ws.first().at(0), none))
      prev = start + ws.first().at(0)
      // The text hangs by its whole indent even where the marker could not.
      let hung = first - p.ind
      pos = calc.max(p.ml, first, prev, if hung < limit { hung } else { 0 })
      i = 1
    }
    let done = false
    while not done {
      // Typst takes a loop of 10,000 passes for an endless one.
      for _ in range(5000) {
        if done { break }
        // 1: the line is full, 2: a line break, 3: the paragraph ends.
        let end = 0
        if i >= items.len() {
          end = 3
        } else {
          let it = items.at(i)
          let k = it.at(0)
          let st = styles.at(it.at(1))
          if k == 3 {
            end = 2
            if frags.len() == 0 and size == 0 { asc = st.a; desc = st.d; size = st.z }
            if it.at(3) == 1 { asc = calc.max(asc, st.a); desc = calc.max(desc, st.d); size = calc.max(size, st.z) }
            i += 1
          } else if k == 1 {
            frags.push((it.at(1), it.at(2), ws.at(i), true, it.at(5)))
            cur += ws.at(i).at(0)
            asc = calc.max(asc, st.a); desc = calc.max(desc, st.d); size = calc.max(size, st.z)
            i += 1
          } else if k == 2 {
            let x = seg-x(kind, pos, prev, cur) + cur
            let stop = none
            for t in p.tabs { if stop == none and t.at(0) > x + eps { stop = t } }
            if stop == none { stop = ((calc.floor((x + eps) / p.dtab) + 1) * p.dtab, 0) }
            if x < p.ml - eps and p.ml < stop.at(0) { stop = (p.ml, 0) }
            if wrap and stop.at(0) > limit + eps and (cur > 0 or segs.len() > 0) {
              end = 1
            } else {
              segs.push((seg-x(kind, pos, prev, cur), frags, vis, it.at(1)))
              prev = x
              pos = stop.at(0)
              kind = stop.at(1)
              frags = ()
              cur = 0
              vis = 0
              asc = calc.max(asc, st.a); desc = calc.max(desc, st.d); size = calc.max(size, st.z)
              i += 1
            }
          } else {
            let j = i + 1
            // A mark that may hang needs no room at the end of a line.
            let need = if it.at(3) == 3 { 0 } else { ws.at(i).at(0) }
            let hanging = 0
            if k == 5 and it.at(6) > 0 {
              if cur == 0 and segs.len() == int(marked) {
                // An operator starts a line without the room before it.
                let lead = it.at(6) * st.z
                need -= lead
                items.at(i).at(2) = std.h(-lead * 1pt) + it.at(2)
                ws.at(i).at(0) = need
                it = items.at(i)
              } else if it.at(7) {
                // A long equation is broken at its relations first.
                while j < items.len() and items.at(j).at(0) == 5 and items.at(j).at(6) > 0 and not items.at(j).at(7) {
                  need += ws.at(j).at(0)
                  j += 1
                }
              }
            }
            while j < items.len() and items.at(j).at(0) == 0 and items.at(j).at(3) in (1, 3) and not items.at(j).at(4) {
              need += hanging
              let width = ws.at(j).at(0)
              hanging = if items.at(j).at(3) == 3 { width } else { 0 }
              need += width - hanging
              j += 1
            }
            let fits(width) = not wrap or seg-x(kind, pos, prev, cur + width) + cur + width <= limit + eps
            let take = none
            if i < long-end or not fits(need) {
              if i >= long-end and not it.at(4) and (cur > 0 or segs.len() > int(marked)) {
                end = 1
              } else {
                // Wider than a whole line: break it between characters.
                long-end = calc.max(long-end, j)
                if it.at(0) != 5 and it.at(3) != 3 and not fits(ws.at(i).at(0)) {
                  let part = ""
                  let used = 0
                  let rest = ""
                  let full = false
                  for c in it.at(2).clusters() {
                    let a = calc.max(snap(chars.at(str(it.at(1)) + c) * st.w, st) + st.t, 0)
                    if not full and (fits(used + a) or (cur == 0 and part == "")) {
                      part += c
                      used += a
                    } else {
                      full = true
                      rest += c
                    }
                  }
                  if part == "" {
                    end = 1
                  } else if rest != "" {
                    take = (part, (used, ..ws.at(i).slice(1)))
                    items.at(i) = (0, it.at(1), rest, 1, it.at(4), it.at(5))
                    ws.at(i) = (ws.at(i).at(0) - used, ..ws.at(i).slice(1))
                  }
                }
              }
            }
            if end == 0 {
              let (t, m) = if take != none { take } else { (it.at(2), ws.at(i)) }
              frags.push((it.at(1), t, m, false, it.at(5)))
              if m.len() > 3 { tall = calc.max(tall, m.at(2) + 0.15 * st.z); deep = calc.max(deep, m.at(3)) }
              cur += m.at(0)
              vis = cur
              asc = calc.max(asc, st.a); desc = calc.max(desc, st.d); size = calc.max(size, st.z)
              if take != none { end = 1 } else { i += 1 }
            }
          }
        }
        if end > 0 {
          // Without wrapping, the spaces that end a line count towards it.
          if not wrap { vis = cur }
          if end == 1 and i < items.len() and items.at(i).at(3) == 2 and frags.len() > 0 {
            let s = frags.last().at(0)
            let a = measure((styles.at(s).i)("-")).width / 1pt
            frags.push((s, "-", (a, styles.at(s).t), false, frags.last().at(4)))
            vis = cur + a
          }
          if end == 3 {
            done = true
            if size == 0 { size = p.mz; asc = p.ma * size; desc = p.md * size }
            if not natural {
              asc = calc.max(asc, p.ma * size)
              desc = calc.max(desc, p.md * size)
            }
          }
          let full = if natural { asc + desc } else { 1.2 * size }
          let k = full / calc.max(asc + desc, 0.001)
          desc *= k
          asc *= k
          // A line of nothing but maths, before the paragraph's mark, is as high
          // as the maths font itself.
          let bare = end < 3 and frags.len() > 0 and segs.len() == int(marked) and frags.all(f => f.at(2).len() > 3)
          if bare { asc = 0.95 * size; desc = 0.2223 * size }
          let towers = bare or tall > asc or deep > desc
          if towers {
            asc = calc.max(asc, tall)
            desc = calc.max(desc, deep)
            full = asc + desc
          }
          let adv = if p.sp.at(0) == 0 { p.sp.at(1) * full } else { p.sp.at(1) }
          // Three quarters of the advance, less what the font itself is short of them.
          let floor = 0.75 * adv - calc.max(0, 0.75 * full - asc)
          let seat = if towers { adv - desc } else if adv > full + 0.0001 { floor } else { calc.max(adv - desc, floor) }
          segs.push((seg-x(kind, pos, prev, vis), frags, vis, none))
          lines.push((
            adv: adv, seat: seat, drop: o2p-dots(seat), desc: desc, asc: asc, segs: segs,
            before: gap-before,
            outer: p.outer,
            after: if p.outer and pi + 1 == paras.len() { p.aft } else { 0 },
            start: segs.first().at(0),
            end: segs.last().at(0) + vis,
            limit: limit, mr: p.mr, al: if p.rtl { (2, 1, 0, 3).at(p.al) } else { p.al }, rtl: p.rtl,
            stretch: p.al == 3 and (end < 3 or p.fi == 2) and segs.len() == 1 + int(marked and lines.len() == 0),
            fi: p.fi,
          ))
          gap-before = 0
          segs = ()
          prev = p.ml
          pos = p.ml
          kind = 0
          frags = ()
          cur = 0
          vis = 0
          asc = 0
          desc = 0
          tall = 0
          deep = 0
          size = 0
          marked = false
        }
      }
    }
    if p.at("together", default: false) {
      let reach = calc.max(..lines.slice(of-before).map(l => l.end))
      for n in range(of-before, lines.len()) { lines.at(n).reach = reach }
    }
  }
  lines
}

// The height of lines below one another. The last one ends at its descent.
#let o2p-pptx-height(lines) = {
  let y = 0
  for (n, l) in lines.enumerate() {
    y += (if n == 0 and not l.outer { 0 } else { l.before }) + (if n + 1 == lines.len() { l.seat + l.desc + l.after } else { l.adv })
  }
  y
}

// The underlines and strikethroughs of a line whose baseline is at `y`.
// `pieces` are its parts: from, to and the style. Neighbours of one kind share
// one rule, which averages what their fonts ask for by their widths.
#let o2p-pptx-rules(styles, pieces, y) = {
  for slot in ("ru", "rs") {
    let groups = ()
    for (from, to, s) in pieces.filter(p => p.at(1) > p.at(0)).sorted(key: p => p.at(0)) {
      let rule = styles.at(s).at(slot)
      if rule == none { continue }
      let part = (to - from, rule, s)
      if groups.len() > 0 and calc.abs(groups.last().to - from) < 0.05 and groups.last().rule.g == rule.g {
        groups.last().to = to
        groups.last().parts.push(part)
      } else {
        groups.push((from: from, to: to, rule: rule, parts: (part,)))
      }
    }
    for (from, to, rule, parts) in groups {
      // Raised text only shares the rule of what it is raised from.
      let level = parts.filter(p => not p.at(1).up)
      let (_, _, s) = parts.first()
      if level.len() > 0 { parts = level }
      let across = parts.map(p => p.at(0)).sum()
      let t = parts.map(p => p.at(0) * p.at(1).t).sum() / across
      let top = y + o2p-dots(parts.map(p => p.at(0) * p.at(1).y).sum() / across)
      let width = to - from
      if t <= 0 { continue }
      t = calc.max(o2p-dots(t), o2p-dot)
      let at(dx, dy, it) = place(std.top + left, dx: (from + dx) * 1pt, dy: (top + dy) * 1pt, it)
      place(std.top + left, (styles.at(s).i)(context {
        let paint = if rule.c == none { text.fill } else { rule.c }
        for (dy, h) in rule.bars {
          let bar(x, w) = at(x, dy * t, rect(width: w * 1pt, height: h * t * 1pt, fill: paint, stroke: none))
          let period = rule.dash.sum(default: 0) * t
          let periods = if period > 0 { calc.ceil(width / period) } else { 0 }
          // Dashes too fine to see are a line.
          if periods == 0 or periods > 2000 or t < 0.02 { bar(0, width) } else {
            let x = 0
            for n in range(periods * rule.dash.len()) {
              if x >= width { break }
              let d = rule.dash.at(calc.rem(n, rule.dash.len())) * t
              if calc.even(n) { bar(x, calc.min(d, width - x)) }
              x += d
            }
          }
        }
        for (dy, h, thick) in rule.waves {
          let thick = if thick == 0 { 0.12 } else { thick * t }
          let half = calc.max(h * t - thick, 0.05)
          // It ends with a whole wave.
          let count = 2 * calc.ceil(width / half / 2 - 0.01)
          let edge(dy) = range(count + 1).map(n => (n * half * 1pt, (dy + calc.rem(n, 2) * half) * 1pt))
          at(0, dy * t, polygon(fill: paint, stroke: none, ..edge(0), ..edge(thick).rev()))
        }
      }))
    }
  }
}

// The first lines, as many as fit whole in `h` and one at least. With an
// ellipsis the last of them gives up letters for it when any are left out.
#let o2p-pptx-cut(styles, h, lines, ellipsis) = {
  let n = 0
  let y = 0
  for l in lines {
    if n > 0 or l.outer { y += l.before }
    if n > 0 and y + l.seat + l.desc + l.after > h + 0.02 { break }
    y += l.adv
    n += 1
  }
  if n >= lines.len() { return lines }
  let kept = lines.slice(0, n)
  let last = kept.pop()
  if ellipsis and last.segs.last().at(1).len() > 0 {
    let (x, frags, width, tab) = last.segs.pop()
    let s = frags.last().at(0)
    let st = styles.at(s)
    let mark = measure((st.i)("…")).width / 1pt + st.t
    let cut = ()
    for (fs, t, m, space, back) in frags {
        // Maths and joined clusters stay whole.
        if m.len() > 2 { cut.push((fs, t, m, space, back)); continue }
      for c in t.clusters() {
        let fst = styles.at(fs)
        cut.push((fs, c, (if space { m.at(0) / t.clusters().len() } else if fst.u { fst.r + fst.t } else { measure((fst.i)(c)).width / 1pt + m.at(1) }, m.at(1)), space, back))
      }
    }
    let used = cut.map(f => f.at(2).at(0)).sum(default: 0)
    for f in cut.rev() {
      if not f.at(3) and x + used + mark <= last.limit + 0.02 { break }
      used -= cut.pop().at(2).at(0)
    }
    cut.push((s, "…", (mark, st.t), false, frags.last().at(4)))
    last.segs.push((x, cut, used + mark, tab))
    last.end = x + used + mark
  }
  kept + (last,)
}

// Place lines in a box `h` high, from its bottom up when they run `back`.
#let o2p-pptx-place(styles, w, h, lines, anchor: 0, center: false, wrap: true, cols: 1, gap: 0, back: false) = {
  if lines.len() == 0 { return }
  let eps = 0.02
  let column-gap = gap

  // Columns: filled one after another, or evenly when that needs too many.
  let col-lines = (lines,)
  if cols > 1 {
    let split = ()
    let col = ()
    let y = 0
    for l in lines {
      if col.len() > 0 and y + l.before + l.adv > h + eps { split.push(col); col = (); y = 0 }
      y += l.before + l.adv
      col.push(l)
    }
    split.push(col)
    if split.len() > cols {
      split = lines.chunks(calc.ceil(lines.len() / cols))
    }
    col-lines = split
  }
  let total = calc.max(..col-lines.map(o2p-pptx-height))
  let head = if anchor == 1 { (h - total) / 2 } else if anchor == 2 { h - total } else { 0 }
  let widest = if center { calc.max(..lines.map(l => l.end + l.mr)) } else { 0 }

  set par(leading: 0pt, spacing: 0pt, justify: false, first-line-indent: 0pt, hanging-indent: 0pt)
  set text(cjk-latin-spacing: none, hyphenate: false)
  for (ci, col) in col-lines.enumerate() {
    let y = head
    for (li, l) in col.enumerate() {
      if li > 0 or l.outer { y += l.before }
      let top-y = if back { h - y - l.adv } else { y }
      let limit = if center { widest - l.mr } else { l.limit }
      let dx = if l.al == 1 { (limit - l.at("reach", default: l.end)) / 2 } else if l.al == 2 { limit - l.end } else { 0 }
      // Without room for a letter, every line starts where the first one does.
      let letter = lines.first().end - lines.first().start
      if wrap and w < letter {
        dx = if l.al == 1 and not center { (w - letter) / 2 } else { 0 }
      }
      dx += ci * (w + gap) + (if center { (w - widest) / 2 } else { 0 })
      // What stands where on the line, for the rules under and through it:
      // from, to and the style.
      let pieces = ()
      for (si, (x, frags, width, tab)) in l.segs.enumerate() {
        // To fill the line: `extra` goes to every space, a share `ease` of what
        // it lacks to half an em too, and `gap` after every letter and space.
        let extra = 0
        let ease = 0
        let gap = 0
        let last = frags.len()
        while last > 0 and frags.at(last - 1).at(3) { last -= 1 }
        if l.stretch and si + 1 == l.segs.len() {
          let seen = frags.slice(0, last)
          let spaces = seen.filter(f => f.at(3))
          let room = calc.max(limit - l.end, 0)
          let joined = seen.any(f => styles.at(f.at(0)).c)
          if not joined and (l.fi == 2 or l.fi == 0 and seen.any(f => styles.at(f.at(0)).e)) {
            let lack = spaces.map(f => calc.max(f.at(1).len() * styles.at(f.at(0)).z / 2 - f.at(2).at(0), 0)).sum(default: 0)
            if lack > 0 { ease = calc.min(room / lack, 1) }
            let gaps = seen.map(o2p-pptx-count).sum(default: 0) - 1
            if gaps > 0 { gap = (room - ease * lack) / gaps } else { x += room / 2 }
          } else if spaces.len() > 0 {
            extra = room / spaces.map(f => f.at(1).len()).sum()
          } else {
            // Nothing can give: the text stands in the middle.
            x += room / 2
          }
        }
        let space-width(f) = {
          let a = f.at(2).at(0) / f.at(1).len()
          a + extra + gap + ease * calc.max(styles.at(f.at(0)).z / 2 - a, 0)
        }
        let widths = frags.enumerate().map(((fi, f)) => {
          if f.at(3) { f.at(1).len() * space-width(f) } else {
            f.at(2).at(0) + gap * (o2p-pptx-count(f) - int(fi + 1 == last))
          }
        })
        let body(from, to) = {
          box(width: 0pt, height: l.asc * 1pt)
          let fi = from
          while fi < to {
            let s = frags.at(fi).at(0)
            let st = styles.at(s)
            let run = {
              while fi < to and frags.at(fi).at(0) == s {
                let (_, t, m, space, _) = frags.at(fi)
                if space {
                  text(tracking: 0pt, spacing: space-width(frags.at(fi)) * 1pt, t)
                } else if m.len() > 3 {
                  o2p-pptx-math(t)
                } else if m.len() > 2 {
                  for c in t.clusters() {
                    let a = measure((st.i)(c)).width / 1pt * st.w
                    box(width: (calc.max(a + st.t, 0) + gap) * 1pt, c)
                  }
                } else if st.u {
                  for c in t.clusters() {
                    if c == "…" { text(c); continue }
                    // Turned about its corner: the middle of a box of no height is not its own.
                    box(width: (st.r + gap) * 1pt, height: 0pt, place(top + left, dy: (st.r - st.x) * 1pt, rotate(-90deg, origin: top + left, box(width: st.r * 1pt, height: st.r * 1pt, align(std.center, text(top-edge: st.b * 1pt, bottom-edge: (st.b - st.r) * 1pt, c))))))
                  }
                } else if st.k {
                  box(skew(ax: -18.778deg, origin: bottom + left, text(tracking: (m.at(1) + gap) * 1pt, bottom-edge: "baseline", t)))
                } else {
                  text(tracking: (m.at(1) + gap) * 1pt, t)
                }
                fi += 1
                // Typst adds no tracking after the last glyph of an item.
                if not space and m.len() == 2 {
                  let after = st.t + (if st.u or fi >= last { 0 } else { gap })
                  if after != 0 { std.h(after * 1pt) }
                }
              }
            }
            (st.o)((st.i)(run))
          }
        }
        // The stretches that run one way each. The spaces after the last word
        // follow the paragraph.
        let runs-back(fi) = if fi < last { frags.at(fi).at(4) } else { l.rtl }
        let from = 0
        let done = 0
        while from < frags.len() {
          let back = runs-back(from)
          let to = from
          let across = 0
          while to < frags.len() and runs-back(to) == back { across += widths.at(to); to += 1 }
          // Right to left, everything is measured from the right edge.
          let left = if l.rtl { 2 * ci * (w + column-gap) + w - dx - x - done - across } else { dx + x + done }
          let at = 0
          for fi in range(from, to) {
            let end = at + widths.at(fi)
            if fi < last or tab != none {
              pieces.push(if back { (left + across - end, left + across - at, frags.at(fi).at(0)) } else { (left + at, left + end, frags.at(fi).at(0)) })
            }
            at = end
          }
          let room = calc.max(across, 0) * 1.2 + 200
          place(top + std.left, dx: (if back { left + across - room } else { left }) * 1pt, dy: (top-y + l.drop - l.asc) * 1pt,
            box(width: room * 1pt, {
              set text(top-edge: l.asc * 1pt, bottom-edge: -l.desc * 1pt, dir: if back { rtl } else { ltr })
              set align(start)
              body(from, to)
            }))
          done += across
          from = to
        }
        if tab != none {
          let (start, end) = (dx + x + done, dx + l.segs.at(si + 1).at(0))
          pieces.push(if l.rtl {
            let edge = 2 * ci * (w + column-gap) + w
            (edge - end, edge - start, tab)
          } else { (start, end, tab) })
        }
      }
      o2p-pptx-rules(styles, pieces, top-y + l.drop)
      y += l.adv
    }
  }
}

#let o2p-pptx-body(styles, w, h, paras, anchor: 0, center: false, wrap: true, cols: 1, gap: 0, back: false, over: 0) = context {
  let lines = o2p-pptx-lines(styles, w, paras, wrap)
  if over > 0 and cols == 1 { lines = o2p-pptx-cut(styles, h, lines, over == 2) }
  o2p-pptx-place(styles, w, h, lines, anchor: anchor, center: center, wrap: wrap, cols: cols, gap: gap, back: back)
}
