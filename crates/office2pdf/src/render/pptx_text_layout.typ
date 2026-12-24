// PowerPoint's own line layout (see pptx_text_layout.rs for the rules).
// Every length is a number of points until a line is placed.

// The lines of a text in columns `w` wide. Needs a context.
#let o2p-pptx-lines(styles, w, paras, wrap) = {
  let grid = 0.125
  let eps = 0.02
  // Width of each item, and the tracking that sets its glyphs on the grid.
  let chars = (:)
  let widths = ()
  for p in paras {
    let row = ()
    for it in p.items {
      if it.at(0) == 2 or it.at(0) == 3 { row.push((0, 0)); continue }
      let st = styles.at(it.at(1))
      let nominal = 0
      let snapped = 0
      let n = 0
      for c in it.at(2).clusters() {
        let key = str(it.at(1)) + c
        let a = chars.at(key, default: none)
        if a == none {
          a = if st.u { st.r } else { measure((st.i)(c)).width / 1pt }
          chars.insert(key, a)
        }
        nominal += a
        snapped += calc.round(a * st.w / grid) * grid
        n += 1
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
    widths.push(row)
  }

  let seg-x(kind, pos, prev, width) = if kind == 1 { calc.max(prev, pos - width / 2) } else if kind == 2 { calc.max(prev, pos - width) } else { pos }

  let lines = ()
  let after = 0
  for (pi, p) in paras.enumerate() {
    let items = p.items
    let ws = widths.at(pi)
    let limit = w - p.mr
    // No indent starts a line outside its box.
    let first = calc.max(p.ml + p.ind, 0)
    let i = 0
    let marked = items.len() > 0 and items.first().at(0) == 4
    let gap-before = if pi == 0 { 0 } else { after + p.bef }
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
    let size = 0
    let long-end = -1
    if marked {
      let s = items.first().at(1)
      segs.push((start, ((s, items.first().at(2), ws.first(), false),), ws.first().at(0)))
      prev = start + ws.first().at(0)
      // The text hangs by its whole indent even where the marker could not.
      let hung = first - p.ind
      pos = calc.max(p.ml, first, prev, if hung < limit { hung } else { 0 })
      i = 1
    }
    let done = false
    while not done {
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
          i += 1
        } else if k == 1 {
          frags.push((it.at(1), it.at(2), ws.at(i), true))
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
            segs.push((seg-x(kind, pos, prev, cur), frags, vis))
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
              if it.at(3) != 3 and not fits(ws.at(i).at(0)) {
                let part = ""
                let used = 0
                let rest = ""
                let full = false
                for c in it.at(2).clusters() {
                  let a = calc.round(chars.at(str(it.at(1)) + c) * st.w / grid) * grid + st.t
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
                  take = (part, (used, ws.at(i).at(1)))
                  items.at(i) = (0, it.at(1), rest, 1, it.at(4))
                  ws.at(i) = (ws.at(i).at(0) - used, ws.at(i).at(1))
                }
              }
            }
          }
          if end == 0 {
            let (t, m) = if take != none { take } else { (it.at(2), ws.at(i)) }
            frags.push((it.at(1), t, m, false))
            cur += m.at(0)
            vis = cur
            asc = calc.max(asc, st.a); desc = calc.max(desc, st.d); size = calc.max(size, st.z)
            if take != none { end = 1 } else { i += 1 }
          }
        }
      }
      if end > 0 {
        if end == 1 and i < items.len() and items.at(i).at(3) == 2 and frags.len() > 0 {
          let s = frags.last().at(0)
          let a = measure((styles.at(s).i)("-")).width / 1pt
          frags.push((s, "-", (a, styles.at(s).t), false))
          vis = cur + a
        }
        if end == 3 {
          done = true
          if size == 0 { size = p.mz; asc = p.ma * size; desc = p.md * size }
          asc = calc.max(asc, p.ma * size)
          desc = calc.max(desc, p.md * size)
        }
        let full = 1.2 * size
        let k = full / calc.max(asc + desc, 0.001)
        desc *= k
        let adv = if p.sp.at(0) == 0 { p.sp.at(1) * full } else { p.sp.at(1) }
        let seat = if adv > full + 0.0001 { 0.75 * adv } else { calc.max(adv - desc, 0.75 * adv) }
        segs.push((seg-x(kind, pos, prev, vis), frags, vis))
        lines.push((
          adv: adv, seat: seat, desc: desc, asc: asc * k, segs: segs,
          before: if lines.len() == 0 { 0 } else { gap-before },
          start: segs.first().at(0),
          end: segs.last().at(0) + vis,
          limit: limit, mr: p.mr, al: if p.rtl { (2, 1, 0, 3).at(p.al) } else { p.al }, rtl: p.rtl,
          stretch: p.al == 3 and end < 3 and segs.len() == 1 + int(marked and lines.len() == 0),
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
        size = 0
        marked = false
      }
    }
  }
  lines
}

// The height of lines below one another. The last one ends at its descent.
#let o2p-pptx-height(lines) = {
  let y = 0
  for (n, l) in lines.enumerate() {
    y += (if n == 0 { 0 } else { l.before }) + (if n + 1 == lines.len() { l.seat + l.desc } else { l.adv })
  }
  y
}

// The first lines, as many as fit whole in `h` and one at least. With an
// ellipsis the last of them gives up letters for it when any are left out.
#let o2p-pptx-cut(styles, h, lines, ellipsis) = {
  let n = lines.len()
  while n > 1 and o2p-pptx-height(lines.slice(0, n)) > h + 0.02 { n -= 1 }
  if n >= lines.len() { return lines }
  let kept = lines.slice(0, n)
  let last = kept.pop()
  if ellipsis and last.segs.last().at(1).len() > 0 {
    let (x, frags, width) = last.segs.pop()
    let s = frags.last().at(0)
    let st = styles.at(s)
    let mark = measure((st.i)("…")).width / 1pt + st.t
    let cut = ()
    for (fs, t, m, space) in frags {
      for c in t.clusters() {
        let fst = styles.at(fs)
        cut.push((fs, c, (if space { m.at(0) / t.clusters().len() } else if fst.u { fst.r + fst.t } else { measure((fst.i)(c)).width / 1pt + m.at(1) }, m.at(1)), space))
      }
    }
    let used = cut.map(f => f.at(2).at(0)).sum(default: 0)
    while cut.len() > 0 and (cut.last().at(3) or x + used + mark > last.limit + 0.02) {
      used -= cut.pop().at(2).at(0)
    }
    cut.push((s, "…", (mark, st.t), false))
    last.segs.push((x, cut, used + mark))
    last.end = x + used + mark
  }
  kept + (last,)
}

// Place lines in a box `h` high, from its bottom up when they run `back`.
#let o2p-pptx-place(styles, w, h, lines, anchor: 0, center: false, wrap: true, cols: 1, gap: 0, back: false) = {
  if lines.len() == 0 { return }
  let eps = 0.02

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
      if li > 0 { y += l.before }
      let limit = if center { widest - l.mr } else { l.limit }
      let dx = if l.al == 1 { (limit - l.end) / 2 } else if l.al == 2 { limit - l.end } else { 0 }
      // Without room for a letter, every line starts where the first one does.
      let letter = lines.first().end - lines.first().start
      if wrap and w < letter {
        dx = if l.al == 1 and not center { (w - letter) / 2 } else { 0 }
      }
      dx += ci * (w + gap) + (if center { (w - widest) / 2 } else { 0 })
      for (si, (x, frags, width)) in l.segs.enumerate() {
        if frags.len() == 0 { continue }
        let extra = 0
        if l.stretch and si + 1 == l.segs.len() {
          let last = frags.len()
          while last > 0 and frags.at(last - 1).at(3) { last -= 1 }
          let gaps = frags.slice(0, last).filter(f => f.at(3)).map(f => f.at(1).len()).sum(default: 0)
          if gaps > 0 { extra = calc.max((limit - l.end) / gaps, 0) }
        }
        let body = {
          box(width: 0pt, height: l.asc * 1pt)
          let fi = 0
          while fi < frags.len() {
            let s = frags.at(fi).at(0)
            let st = styles.at(s)
            let run = {
              while fi < frags.len() and frags.at(fi).at(0) == s {
                let (_, t, m, space) = frags.at(fi)
                fi += 1
                if space {
                  text(tracking: 0pt, spacing: (m.at(0) / t.len() + extra) * 1pt, t)
                } else if st.u {
                  for c in t.clusters() {
                    if c == "…" { text(c); continue }
                    // Turned about its corner: the middle of a box of no height is not its own.
                    box(width: st.r * 1pt, height: 0pt, place(top + left, dy: (st.r - st.x) * 1pt, rotate(-90deg, origin: top + left, box(width: st.r * 1pt, height: st.r * 1pt, align(std.center, text(top-edge: st.b * 1pt, bottom-edge: (st.b - st.r) * 1pt, c))))))
                  }
                } else if st.k {
                  box(skew(ax: -18.778deg, origin: bottom + left, text(tracking: m.at(1) * 1pt, bottom-edge: "baseline", t)))
                } else {
                  text(tracking: m.at(1) * 1pt, t)
                }
                // Typst adds no tracking after the last glyph of an item.
                if not space and st.t != 0 { std.h(st.t * 1pt) }
              }
            }
            (st.o)((st.i)(run))
          }
        }
        let room = calc.max(width, 0) * 1.2 + 200
        // Right to left, everything is measured from the right edge.
        let at = if l.rtl { 2 * ci * (w + gap) + w - dx - x - room } else { dx + x }
        place(top + left, dx: at * 1pt, dy: ((if back { h - y - l.adv } else { y }) + l.seat - l.asc) * 1pt,
          box(width: room * 1pt, {
            set text(top-edge: l.asc * 1pt, bottom-edge: -l.desc * 1pt, dir: if l.rtl { rtl } else { ltr })
            set align(start)
            body
          }))
      }
      y += l.adv
    }
  }
}

#let o2p-pptx-body(styles, w, h, paras, anchor: 0, center: false, wrap: true, cols: 1, gap: 0, back: false, over: 0) = context {
  let lines = o2p-pptx-lines(styles, w, paras, wrap)
  if over > 0 and cols == 1 { lines = o2p-pptx-cut(styles, h, lines, over == 2) }
  o2p-pptx-place(styles, w, h, lines, anchor: anchor, center: center, wrap: wrap, cols: cols, gap: gap, back: back)
}
