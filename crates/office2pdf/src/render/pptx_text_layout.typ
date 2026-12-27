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

// How wide some fonts of Windows set the characters from space to tilde, in
// 2048ths of an em: the fonts that stand in for them set these otherwise.
#let o2p-ascii-advances = (
  "malgun gothic": (720, 592, 809, 1242, 1128, 1713, 1675, 475, 624, 624, 870, 1435, 448, 840, 448, 811, 1128, 1128, 1128, 1128, 1128, 1128, 1128, 1128, 1128, 1128, 448, 448, 1435, 1435, 1435, 942, 2006, 1348, 1195, 1300, 1469, 1059, 1021, 1437, 1484, 553, 737, 1209, 983, 1878, 1567, 1584, 1169, 1584, 1249, 1112, 1093, 1439, 1299, 1953, 1231, 1154, 1193, 624, 1564, 624, 1435, 872, 557, 1065, 1230, 968, 1233, 1096, 648, 1233, 1185, 504, 504, 1036, 504, 1802, 1184, 1227, 1230, 1233, 724, 887, 706, 1184, 998, 1508, 952, 1009, 946, 624, 490, 624, 1435),
  "malgun gothic bold": (720, 662, 975, 1245, 1187, 1793, 1755, 577, 733, 733, 934, 1473, 536, 847, 536, 899, 1187, 1187, 1187, 1187, 1187, 1187, 1187, 1187, 1187, 1187, 536, 536, 1473, 1473, 1473, 926, 2005, 1441, 1305, 1308, 1527, 1103, 1074, 1479, 1576, 635, 882, 1321, 1049, 1975, 1634, 1590, 1259, 1590, 1339, 1159, 1193, 1497, 1374, 2068, 1338, 1242, 1252, 733, 1564, 733, 1473, 872, 632, 1112, 1283, 998, 1282, 1126, 763, 1282, 1243, 562, 572, 1137, 562, 1891, 1246, 1269, 1283, 1282, 806, 946, 787, 1246, 1099, 1629, 1103, 1097, 990, 733, 632, 733, 1473),
  "microsoft yahei": (606, 640, 892, 1307, 1201, 1822, 1782, 525, 684, 684, 932, 1519, 493, 886, 493, 875, 1201, 1201, 1201, 1201, 1201, 1201, 1201, 1201, 1201, 1201, 493, 493, 1519, 1519, 1519, 989, 2112, 1441, 1285, 1370, 1560, 1126, 1088, 1523, 1584, 602, 811, 1300, 1051, 2001, 1665, 1669, 1253, 1669, 1337, 1182, 1174, 1529, 1385, 2084, 1321, 1236, 1270, 684, 852, 684, 1519, 918, 604, 1132, 1308, 1027, 1310, 1162, 710, 1310, 1261, 545, 547, 1115, 545, 1919, 1262, 1302, 1308, 1310, 782, 948, 763, 1262, 1075, 1617, 1038, 1084, 1007, 684, 551, 684, 1519),
  "microsoft yahei bold": (610, 714, 1067, 1311, 1263, 1907, 1866, 631, 798, 798, 998, 1559, 585, 894, 585, 968, 1263, 1263, 1263, 1263, 1263, 1263, 1263, 1263, 1263, 1263, 585, 585, 1559, 1559, 1559, 971, 2109, 1540, 1400, 1379, 1621, 1171, 1143, 1567, 1682, 687, 963, 1419, 1120, 2106, 1737, 1676, 1346, 1676, 1430, 1232, 1281, 1590, 1464, 2204, 1434, 1328, 1332, 798, 951, 798, 1559, 918, 683, 1183, 1364, 1058, 1361, 1192, 830, 1361, 1322, 606, 618, 1221, 606, 2011, 1327, 1346, 1364, 1361, 868, 1011, 848, 1327, 1182, 1744, 1198, 1176, 1052, 798, 699, 798, 1559),
  "microsoft jhenghei": (512, 623, 852, 1307, 1187, 1803, 1763, 500, 657, 657, 916, 1510, 472, 884, 472, 854, 1187, 1187, 1187, 1187, 1187, 1187, 1187, 1187, 1187, 1187, 472, 472, 1510, 1510, 1510, 992, 2112, 1419, 1258, 1368, 1546, 1115, 1075, 1513, 1562, 582, 776, 1273, 1035, 1977, 1649, 1667, 1231, 1667, 1315, 1171, 1150, 1515, 1367, 2056, 1296, 1215, 1256, 657, 830, 657, 1510, 918, 586, 1121, 1295, 1019, 1298, 1154, 682, 1298, 1247, 531, 530, 1090, 531, 1897, 1246, 1292, 1295, 1298, 762, 934, 743, 1246, 1050, 1587, 1002, 1062, 996, 657, 516, 657, 1510),
  "microsoft jhenghei bold": (512, 988, 946, 1308, 1220, 1848, 1808, 557, 719, 719, 952, 1531, 521, 889, 521, 904, 1220, 1220, 1220, 1220, 1220, 1220, 1220, 1220, 1220, 1220, 521, 521, 1531, 1531, 1531, 983, 2111, 1472, 1320, 1373, 1579, 1140, 1105, 1537, 1614, 628, 858, 1337, 1072, 2032, 1687, 1671, 1281, 1671, 1365, 1197, 1207, 1548, 1409, 2121, 1356, 1264, 1289, 719, 883, 719, 1531, 918, 628, 1148, 1325, 1036, 1325, 1171, 747, 1325, 1280, 564, 569, 1147, 564, 1947, 1282, 1316, 1325, 1325, 808, 967, 789, 1282, 1108, 1656, 1087, 1112, 1021, 719, 596, 719, 1531),
  "palatino linotype": (512, 569, 760, 981, 1024, 1720, 1593, 426, 682, 682, 797, 1024, 512, 682, 512, 656, 1024, 1024, 1024, 1024, 1024, 1024, 1024, 1024, 1024, 1024, 512, 512, 1024, 1024, 1024, 909, 1399, 1593, 1251, 1452, 1585, 1251, 1139, 1563, 1704, 690, 682, 1487, 1251, 1937, 1702, 1610, 1237, 1610, 1368, 1075, 1255, 1593, 1479, 2048, 1366, 1366, 1366, 682, 1241, 682, 1024, 1024, 682, 1024, 1133, 909, 1251, 981, 682, 1139, 1192, 596, 479, 1139, 596, 1808, 1192, 1118, 1231, 1147, 809, 868, 668, 1235, 1157, 1708, 1057, 1139, 1024, 682, 1024, 682, 1024),
  "palatino linotype bold": (512, 569, 789, 986, 1024, 1821, 1706, 465, 682, 682, 909, 1024, 512, 682, 512, 606, 1024, 1024, 1024, 1024, 1024, 1024, 1024, 1024, 1024, 1024, 512, 512, 1024, 1024, 1024, 909, 1428, 1593, 1353, 1479, 1702, 1241, 1142, 1706, 1706, 797, 797, 1576, 1241, 2048, 1706, 1706, 1250, 1706, 1462, 1251, 1366, 1593, 1593, 2048, 1366, 1366, 1366, 682, 606, 682, 1024, 1024, 682, 1024, 1251, 909, 1251, 1024, 797, 1138, 1251, 682, 682, 1251, 682, 1821, 1251, 1139, 1251, 1251, 797, 909, 682, 1251, 1138, 1706, 1024, 1139, 1024, 635, 1024, 635, 1024),
  "palatino linotype italic": (512, 682, 1024, 980, 1024, 1821, 1593, 682, 682, 682, 797, 1024, 512, 682, 512, 607, 1024, 1024, 1024, 1024, 1024, 1024, 1024, 1024, 1024, 1024, 512, 512, 1024, 1024, 1024, 1024, 1399, 1479, 1251, 1366, 1593, 1251, 1138, 1479, 1593, 682, 682, 1366, 1139, 1933, 1593, 1593, 1251, 1593, 1366, 1138, 1252, 1593, 1347, 1933, 1478, 1366, 1366, 682, 1241, 682, 1024, 1024, 682, 909, 948, 833, 1024, 797, 569, 1024, 1024, 569, 569, 909, 569, 1593, 1139, 909, 1024, 948, 797, 797, 682, 1139, 1024, 1479, 1024, 1024, 909, 682, 1024, 682, 1024),
  "palatino linotype bold italic": (512, 682, 1024, 987, 1024, 1821, 1706, 512, 682, 682, 909, 1024, 512, 796, 512, 645, 1024, 1024, 1024, 1024, 1024, 1024, 1024, 1024, 1024, 1024, 512, 512, 1024, 1024, 1024, 909, 1428, 1479, 1366, 1403, 1593, 1251, 1139, 1593, 1594, 797, 797, 1479, 1251, 1933, 1593, 1706, 1366, 1706, 1479, 1139, 1251, 1593, 1366, 2048, 1479, 1251, 1366, 682, 1241, 682, 1024, 1022, 682, 1139, 1100, 909, 1139, 909, 682, 1024, 1139, 682, 682, 1139, 682, 1706, 1139, 1139, 1139, 1100, 797, 909, 797, 1139, 1139, 1706, 1024, 1139, 1024, 682, 1024, 682, 1024),
  "simsun": (1024,) * 95,
  "ms gothic": (1024,) * 95,
  "ms pgothic": (624, 448, 1024, 1024, 1024, 1024, 1216, 416, 624, 624, 1024, 1024, 416, 1024, 416, 1024, 1024, 1024, 1024, 1024, 1024, 1024, 1024, 1024, 1024, 1024, 416, 416, 1024, 1024, 1024, 928, 1368, 1296, 1304, 1360, 1328, 1160, 1128, 1392, 1312, 504, 1112, 1224, 1104, 1520, 1312, 1448, 1264, 1448, 1280, 1232, 1208, 1312, 1296, 1520, 1232, 1208, 1160, 688, 1032, 688, 848, 624, 848, 976, 1016, 1024, 1016, 1024, 624, 944, 1024, 432, 448, 944, 432, 1504, 1024, 1040, 1016, 1016, 712, 944, 720, 1024, 976, 1328, 944, 976, 936, 480, 480, 480, 848),
  "yu gothic": (584, 680, 834, 1192, 1184, 1642, 1473, 457, 791, 791, 975, 1483, 528, 891, 528, 991, 1139, 1139, 1139, 1139, 1139, 1139, 1139, 1139, 1139, 1139, 582, 582, 1483, 1483, 1483, 1065, 1769, 1329, 1391, 1397, 1526, 1268, 1245, 1487, 1526, 598, 819, 1417, 1223, 1882, 1532, 1499, 1354, 1499, 1370, 1286, 1288, 1511, 1329, 1905, 1327, 1329, 1264, 791, 1169, 791, 1034, 1024, 1024, 1143, 1188, 1057, 1184, 1143, 707, 1122, 1188, 537, 602, 1085, 537, 1763, 1188, 1149, 1188, 1184, 745, 1042, 721, 1190, 1001, 1589, 1001, 1008, 942, 791, 782, 791, 1450),
  "yu gothic bold": (584, 737, 903, 1270, 1272, 1724, 1554, 489, 823, 823, 1038, 1520, 571, 881, 571, 1024, 1174, 1174, 1174, 1174, 1174, 1174, 1174, 1174, 1174, 1174, 625, 625, 1520, 1520, 1520, 1167, 1815, 1405, 1452, 1470, 1581, 1327, 1300, 1565, 1591, 659, 870, 1466, 1278, 1950, 1599, 1567, 1419, 1567, 1432, 1350, 1348, 1579, 1405, 1872, 1401, 1405, 1315, 825, 1260, 825, 1030, 1024, 1024, 1192, 1255, 1130, 1257, 1204, 770, 1190, 1266, 586, 637, 1167, 590, 1866, 1266, 1214, 1255, 1257, 803, 1092, 778, 1266, 1092, 1712, 1092, 1092, 989, 827, 827, 827, 1470),
  "verdana": (720, 806, 940, 1676, 1302, 2204, 1488, 550, 930, 930, 1302, 1676, 745, 930, 745, 930, 1302, 1302, 1302, 1302, 1302, 1302, 1302, 1302, 1302, 1302, 930, 930, 1676, 1676, 1676, 1117, 2048, 1400, 1404, 1430, 1578, 1295, 1177, 1588, 1539, 862, 931, 1419, 1140, 1726, 1532, 1612, 1235, 1612, 1424, 1400, 1262, 1499, 1400, 2025, 1403, 1260, 1403, 930, 930, 930, 1676, 1302, 1302, 1230, 1276, 1067, 1276, 1220, 720, 1276, 1296, 562, 705, 1212, 562, 1992, 1296, 1243, 1276, 1276, 874, 1067, 807, 1296, 1212, 1676, 1212, 1212, 1076, 1300, 930, 1300, 1676),
  "verdana bold": (700, 824, 1203, 1776, 1456, 2605, 1766, 680, 1113, 1113, 1456, 1776, 740, 983, 740, 1412, 1456, 1456, 1456, 1456, 1456, 1456, 1456, 1456, 1456, 1456, 824, 824, 1776, 1776, 1776, 1263, 1974, 1590, 1560, 1482, 1700, 1399, 1332, 1661, 1715, 1118, 1137, 1579, 1305, 1941, 1734, 1741, 1501, 1741, 1602, 1455, 1396, 1663, 1564, 2311, 1564, 1509, 1417, 1113, 1412, 1113, 1776, 1456, 1456, 1368, 1432, 1205, 1432, 1360, 865, 1432, 1459, 700, 825, 1374, 700, 2167, 1459, 1406, 1432, 1432, 1018, 1215, 933, 1459, 1331, 2006, 1370, 1333, 1222, 1456, 1113, 1456, 1776),
  "verdana bold italic": (700, 824, 1203, 1776, 1456, 2605, 1766, 680, 1113, 1113, 1456, 1776, 740, 983, 740, 1412, 1456, 1456, 1456, 1456, 1456, 1456, 1456, 1456, 1456, 1456, 824, 824, 1776, 1776, 1776, 1263, 1974, 1590, 1560, 1482, 1700, 1399, 1332, 1661, 1715, 1118, 1137, 1579, 1305, 1941, 1734, 1741, 1501, 1741, 1602, 1455, 1396, 1663, 1564, 2311, 1564, 1509, 1417, 1113, 1412, 1113, 1776, 1456, 1456, 1368, 1432, 1205, 1432, 1360, 865, 1432, 1459, 700, 825, 1374, 700, 2167, 1459, 1404, 1432, 1432, 1018, 1215, 933, 1459, 1329, 2006, 1370, 1333, 1222, 1456, 1113, 1456, 1776),
  "verdana italic": (720, 806, 940, 1676, 1302, 2204, 1488, 550, 930, 930, 1302, 1676, 745, 930, 745, 930, 1302, 1302, 1302, 1302, 1302, 1302, 1302, 1302, 1302, 1302, 930, 930, 1676, 1676, 1676, 1117, 2048, 1398, 1404, 1430, 1568, 1295, 1177, 1588, 1539, 862, 931, 1419, 1140, 1726, 1532, 1612, 1235, 1612, 1424, 1400, 1262, 1499, 1398, 2028, 1403, 1260, 1403, 930, 930, 930, 1676, 1302, 1302, 1230, 1276, 1067, 1276, 1220, 720, 1273, 1296, 562, 705, 1202, 562, 1993, 1296, 1243, 1276, 1276, 874, 1067, 807, 1296, 1210, 1676, 1212, 1210, 1076, 1300, 930, 1300, 1676),
)
// What `c` takes in the font its text names, where `measured` is what it takes
// in the one that draws it.
#let o2p-advance(c, measured, st) = {
  if st.v != none and c.len() == 1 {
    let at = str.to-unicode(c) - 32
    if at >= 0 and at < 95 { return o2p-ascii-advances.at(st.v).at(at) * st.z / 2048 }
  }
  measured * st.w
}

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
        let b = snap(o2p-advance(c, a, st), st)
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
                    let a = calc.max(snap(o2p-advance(c, chars.at(str(it.at(1)) + c), st), st) + st.t, 0)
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
                    let a = o2p-advance(c, measure((st.i)(c)).width / 1pt, st)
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
                  let own = if st.w > 1 or st.v != none { m.at(1) } else { st.t }
                  let after = own + (if st.u or fi >= last { 0 } else { gap })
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
