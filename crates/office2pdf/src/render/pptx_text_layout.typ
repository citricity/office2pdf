// PowerPoint's own line layout (see pptx_text_layout.rs for the rules).
// Every length is a number of points until a line is placed.

// An equation, in Cambria Math where it is installed.
#let o2p-pptx-math(it) = {
  set text(top-edge: 0pt, bottom-edge: 0pt)
  show math.equation: set text(font: ("Cambria Math", "Sarbria Math", "New Computer Modern Math"))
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

// A formula in a frame.
#let o2p-math-frame(it) = context {
  let (width, up, down) = o2p-math-extent(it)
  let room = 0.2 * text.size
  box(width: width + 2 * room, height: up + down + 2 * room, baseline: down + room, stroke: 0.065em, {
    set text(top-edge: 0pt, bottom-edge: 0pt)
    place(top + std.left, dx: room, dy: room, it)
  })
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
  "segoe ui": (561, 582, 803, 1210, 1104, 1675, 1638, 471, 618, 618, 854, 1401, 444, 819, 444, 799, 1104, 1104, 1104, 1104, 1104, 1104, 1104, 1104, 1104, 1104, 444, 444, 1401, 1401, 1401, 918, 1956, 1321, 1174, 1268, 1436, 1036, 999, 1405, 1454, 545, 731, 1188, 965, 1839, 1532, 1544, 1147, 1544, 1225, 1087, 1073, 1407, 1272, 1913, 1208, 1133, 1167, 618, 776, 618, 1401, 850, 549, 1042, 1204, 946, 1206, 1071, 641, 1206, 1159, 496, 496, 1018, 496, 1763, 1159, 1200, 1204, 1206, 713, 868, 694, 1159, 981, 1481, 940, 991, 926, 618, 489, 618, 1401),
  "segoe ui bold": (565, 670, 1010, 1212, 1178, 1776, 1741, 600, 756, 756, 932, 1448, 555, 827, 555, 907, 1178, 1178, 1178, 1178, 1178, 1178, 1178, 1178, 1178, 1178, 555, 555, 1448, 1448, 1448, 897, 1954, 1440, 1313, 1278, 1509, 1090, 1065, 1456, 1569, 649, 911, 1329, 1047, 1960, 1618, 1552, 1257, 1552, 1337, 1149, 1200, 1481, 1366, 2058, 1341, 1243, 1243, 756, 893, 756, 1448, 850, 643, 1102, 1270, 983, 1268, 1108, 784, 1268, 1233, 582, 582, 1145, 582, 1876, 1239, 1251, 1270, 1268, 815, 901, 797, 1239, 1110, 1632, 1130, 1102, 981, 756, 668, 756, 1448),
  "segoe ui italic": (563, 653, 766, 1210, 1104, 1686, 1577, 463, 623, 623, 856, 1403, 446, 819, 446, 811, 1104, 1104, 1104, 1104, 1104, 1104, 1104, 1104, 1104, 1104, 446, 446, 1403, 1403, 1403, 881, 1966, 1294, 1174, 1309, 1458, 1022, 1001, 1409, 1450, 545, 709, 1229, 948, 1675, 1538, 1544, 1178, 1544, 1192, 1018, 1077, 1411, 1286, 1903, 1210, 1135, 1167, 623, 791, 623, 1403, 850, 715, 1110, 1110, 893, 1110, 997, 604, 1110, 1141, 530, 492, 1004, 530, 1757, 1151, 1096, 1110, 1110, 727, 809, 662, 1143, 969, 1475, 932, 991, 926, 623, 492, 623, 1403),
  "segoe ui bold italic": (563, 709, 1010, 1171, 1180, 1778, 1640, 600, 758, 758, 932, 1450, 555, 827, 555, 909, 1180, 1180, 1180, 1180, 1180, 1180, 1180, 1180, 1180, 1180, 555, 555, 1450, 1450, 1450, 920, 1954, 1440, 1327, 1300, 1542, 1085, 1067, 1452, 1565, 649, 907, 1333, 1049, 1782, 1636, 1554, 1290, 1554, 1311, 1100, 1202, 1481, 1366, 2064, 1341, 1245, 1243, 758, 895, 758, 1450, 850, 899, 1214, 1214, 946, 1214, 1065, 768, 1214, 1225, 649, 539, 1151, 649, 1866, 1225, 1178, 1214, 1214, 819, 899, 768, 1225, 1092, 1628, 1122, 1102, 995, 758, 668, 758, 1450),
  "segoe ui light": (561, 582, 686, 1237, 1055, 1606, 1427, 438, 578, 578, 831, 1331, 455, 815, 455, 750, 1055, 729, 1055, 1055, 1087, 1055, 1055, 1022, 1055, 1055, 455, 455, 1331, 1331, 1331, 881, 1933, 1288, 1114, 1272, 1380, 1024, 952, 1368, 1386, 467, 664, 1079, 938, 1706, 1452, 1559, 1114, 1544, 1137, 1018, 1047, 1327, 1237, 1833, 1153, 1106, 1167, 578, 750, 578, 1331, 850, 508, 1012, 1147, 909, 1147, 1034, 565, 1147, 1096, 420, 420, 909, 420, 1683, 1096, 1149, 1147, 1147, 676, 795, 608, 1096, 928, 1386, 862, 928, 950, 578, 463, 578, 1331),
  "segoe ui light italic": (563, 537, 662, 1237, 1055, 1632, 1470, 414, 588, 588, 831, 1331, 455, 815, 455, 791, 1055, 836, 958, 1055, 1032, 942, 1055, 944, 1026, 1055, 455, 455, 1331, 1331, 1331, 756, 1966, 1206, 1106, 1294, 1386, 989, 952, 1421, 1386, 467, 655, 1079, 868, 1706, 1452, 1544, 1114, 1544, 1137, 1018, 1047, 1327, 1282, 1767, 1153, 1106, 1167, 588, 791, 588, 1331, 850, 614, 1071, 1071, 838, 1071, 956, 528, 1071, 1102, 428, 428, 891, 428, 1704, 1104, 1061, 1071, 1071, 684, 795, 608, 1104, 928, 1386, 883, 928, 950, 588, 463, 588, 1331),
  "segoe ui semibold": (563, 623, 897, 1210, 1137, 1720, 1464, 528, 680, 680, 889, 1421, 494, 823, 494, 848, 1137, 823, 1137, 1137, 1180, 1137, 1143, 1098, 1137, 1143, 494, 494, 1421, 1421, 1421, 909, 1956, 1374, 1237, 1272, 1468, 1061, 1028, 1427, 1505, 598, 811, 1251, 1001, 1892, 1571, 1548, 1196, 1548, 1276, 1114, 1130, 1440, 1315, 1978, 1268, 1182, 1202, 680, 829, 680, 1421, 850, 592, 1069, 1235, 963, 1235, 1087, 707, 1235, 1192, 535, 535, 1075, 535, 1815, 1194, 1223, 1235, 1235, 758, 883, 739, 1194, 1038, 1548, 1026, 1040, 950, 680, 569, 680, 1421),
  "segoe ui semibold italic": (563, 682, 889, 1190, 1143, 1733, 1481, 530, 690, 690, 895, 1425, 500, 823, 500, 860, 1169, 844, 1040, 987, 1153, 1020, 1114, 1026, 1143, 1124, 500, 500, 1425, 1425, 1425, 899, 1960, 1366, 1249, 1305, 1499, 1053, 1034, 1430, 1507, 598, 809, 1280, 997, 1729, 1587, 1548, 1235, 1548, 1251, 1059, 1139, 1446, 1325, 1982, 1276, 1190, 1204, 690, 844, 690, 1425, 850, 807, 1161, 1161, 920, 1161, 1030, 686, 1161, 1184, 590, 514, 1077, 590, 1810, 1188, 1137, 1161, 1161, 772, 854, 715, 1184, 1030, 1550, 1026, 1047, 961, 690, 580, 690, 1425),
  "segoe ui semilight": (561, 582, 743, 1223, 1079, 1640, 1436, 455, 598, 598, 842, 1366, 449, 817, 449, 774, 1079, 768, 1079, 1079, 1124, 1079, 1079, 1034, 1079, 1079, 449, 449, 1366, 1366, 1366, 899, 1944, 1303, 1145, 1270, 1409, 1030, 977, 1386, 1419, 506, 696, 1133, 950, 1772, 1493, 1550, 1130, 1550, 1182, 1053, 1061, 1366, 1253, 1874, 1180, 1118, 1167, 598, 764, 598, 1366, 850, 528, 1026, 1176, 928, 1176, 1053, 602, 1176, 1126, 459, 459, 963, 459, 1722, 1126, 1174, 1176, 1176, 694, 831, 651, 1128, 954, 1434, 901, 958, 938, 598, 475, 598, 1366),
  "segoe ui semilight italic": (563, 590, 711, 1225, 1077, 1657, 1530, 436, 604, 604, 844, 1364, 451, 817, 451, 801, 1110, 817, 979, 940, 1087, 963, 1063, 965, 1049, 1071, 451, 451, 1364, 1364, 1364, 813, 1966, 1247, 1137, 1300, 1419, 1004, 975, 1415, 1415, 504, 680, 1149, 905, 1692, 1493, 1544, 1143, 1544, 1161, 1018, 1061, 1366, 1284, 1831, 1180, 1118, 1167, 604, 791, 604, 1364, 850, 662, 1090, 1090, 862, 1090, 975, 563, 1090, 1120, 475, 457, 942, 475, 1729, 1126, 1077, 1090, 1090, 705, 801, 633, 1122, 946, 1427, 905, 956, 938, 604, 475, 604, 1364),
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

// The clusters of text whose letters join. A sign that stacks the next letter
// under it keeps that one, which Unicode's own clusters part in some scripts.
#let o2p-joined-clusters(t) = {
  let whole = ()
  let stacks = false
  for c in t.clusters() {
    if stacks { whole.last() += c } else { whole.push(c) }
    stacks = c.ends-with(regex("[\u{94D}\u{9CD}\u{A4D}\u{ACD}\u{B4D}\u{C4D}\u{CCD}\u{D4D}\u{17D2}]"))
  }
  whole
}

// What a line may break between, or a row of stacked text hold.
#let o2p-parts(st, t) = if st.c or st.u { o2p-joined-clusters(t) } else { t.clusters() }

// The letters of a part of a line. An equation stands as one.
#let o2p-pptx-count(f, styles) = if f.at(2).len() > 4 { 0 } else if f.at(2).len() > 3 { 1 } else { o2p-parts(styles.at(str(f.at(0))), f.at(1)).len() }

// The style of the last letters of a part of a line: an emoji's sets anything
// at the size of its picture.
#let o2p-letter-style(styles, frags) = {
  let letters = frags.rev().find(f => styles.at(f.at(0)).e != none)
  if letters == none { frags.last().at(0) } else { letters.at(0) }
}

// What of a number and its unit stays together where text runs backwards.
#let o2p-in-word = regex("[\\p{L}\\p{N}%°]")
#let o2p-letter = regex("\\p{L}")

// The lines of a text in columns `w` wide. Needs a context.
#let o2p-pptx-lines(styles, w, paras, wrap) = {
  // Letters keep to eighths of a point, to which any spacing adds as it is.
  let snap(advance, st) = calc.round(advance * 8) / 8
  let eps = 0.004
  let digits = ("0", "1", "2", "3", "4", "5", "6", "7", "8", "9")
  // Width of each item, and the tracking that sets its glyphs on the grid.
  let chars = (:)
  let widths = ()
  // How far the letter after a dash moves back to it, by its item.
  let leads = ()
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
      for c in (if st.u { o2p-joined-clusters(it.at(2)) } else { it.at(2).clusters() }) {
        let key = str(it.at(1)) + c
        let a = chars.at(key, default: none)
        if a == none {
          // Typst trims an East Asian mark that starts or ends its line, which
          // room on either side keeps it from.
          a = if st.u { st.r } else if st.e == true { measure(std.h(1pt) + (st.i)(c) + std.h(1pt)).width / 1pt - 2 } else { measure((st.i)(c)).width / 1pt }
          chars.insert(key, a)
        }
        nominal += a
        let b = snap(o2p-advance(c, a, st), st)
        snapped += b
        packed += calc.max(b + st.t, 0)
        n += 1
      }
      if st.c and it.at(0) != 1 {
        // Joined letters are as wide as their word is, whose own letter
        // spacing Typst leaves out after the last of them alone.
        row.push((calc.max(measure((st.i)(it.at(2))).width / 1pt + st.t, 0), st.t))
        continue
      }
      if packed > snapped + n * st.t + 0.001 {
        // No spacing takes a letter back past where it starts.
        row.push((packed, st.t, true))
        continue
      }
      let kerned = if n > 1 and it.at(0) != 1 and not st.u {
        measure((st.i)(it.at(2))).width / 1pt - nominal - (n - 1) * st.t
      } else { 0 }
      row.push((snapped + kerned + n * st.t, st.t + (snapped - nominal) / calc.max(n, 1)))
    }
    // A single space is kerned with the letters beside it.
    for i in range(1, calc.max(p.items.len() - 1, 1)) {
      let (before, it, next) = p.items.slice(i - 1, i + 2)
      if it.at(0) != 1 or it.at(2) != " " or before.at(0) != 0 or next.at(0) != 0 { continue }
      let (s, st, blank) = (str(before.at(1)), styles.at(before.at(1)), styles.at(it.at(1)))
      // Typst trims East Asian marks that it measures alone.
      if next.at(1) != before.at(1) or st.u or st.c or st.e == true or it.at(5) { continue }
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
    // A line may break after a dash, which is kerned with the next letter still.
    let lead = (:)
    for i in range(1, p.items.len()) {
      let (before, it) = p.items.slice(i - 1, i + 1)
      if it.at(0) != 0 or before.at(0) != 0 or it.at(1) != before.at(1) or it.at(5) or before.at(5) { continue }
      let st = styles.at(it.at(1))
      let dash = before.at(2).clusters().last()
      if dash not in ("-", "–", "—") or st.u or st.c or st.e == true { continue }
      let (s, first) = (str(it.at(1)), it.at(2).clusters().first())
      let key = s + dash + " " + first + "|"
      let kern = chars.at(key, default: none)
      if kern == none {
        kern = measure((st.i)(dash + first)).width / 1pt - chars.at(s + dash) - chars.at(s + first) - st.t
        if calc.abs(kern) < 0.004 * st.z or calc.abs(kern) > 0.25 * st.z { kern = 0 }
        chars.insert(key, kern)
      }
      if kern != 0 { lead.insert(str(i), kern) }
    }
    leads.push(lead)
    widths.push(row)
  }


  let lines = ()
  let after = 0
  for (pi, p) in paras.enumerate() {
    let items = p.items
    let ws = widths.at(pi)
    let of-before = lines.len()
    // What a word is joined to stays on its line: where that ends, and how
    // wide it is but for a mark at its end that may hang. `related` is the same
    // for the parts of an equation up to its next relation.
    let chains = ()
    let related = ()
    for i in range(items.len()).rev() {
      let (chain, relation) = ((i + 1, 0), (i + 1, 0))
      if i + 1 < items.len() {
        let next = items.at(i + 1)
        let width = ws.at(i + 1).at(0)
        if next.at(0) == 0 and next.at(3) in (1, 3) and not next.at(4) {
          let (end, rest) = chains.last()
          chain = (end, rest + if end == i + 2 and next.at(3) == 3 { 0 } else { width })
        }
        if next.at(0) == 5 and next.at(6) > 0 and not next.at(7) {
          let (end, rest) = related.last()
          relation = (end, rest + width)
        }
      }
      chains.push(chain)
      related.push(relation)
    }
    chains = chains.rev()
    related = related.rev()
    let limit = w - p.mr
    // A line's room ends on an eighth of a point.
    let edge = if wrap { calc.floor((limit + eps) * 8) / 8 + eps } else { limit }
    // Where text of a width starts after a tab: at the stop, around it (1), up
    // to it (2) or with its number there (4). Text that would cross the edge of
    // the box moves back as far as the text before it.
    let seg-x(kind, pos, prev, width) = if kind == 0 { pos } else {
      let x = pos - if kind == 1 { width / 2 } else if kind == 2 { width } else { 0 }
      calc.max(prev, if wrap { calc.min(x, edge - eps - width) } else { x })
    }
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
    // The letters of the word that is broken, its item and where to go on.
    let letters = ()
    let letters-of = -1
    let letters-from = 0
    if marked {
      let s = items.first().at(1)
      segs.push((start, ((s, items.first().at(2), ws.first(), false, items.first().at(5)),), ws.first().at(0), none))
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
            if frags.len() == 0 and size == 0 { asc = st.a; desc = st.d; size = st.l }
            if it.at(3) == 1 { asc = calc.max(asc, st.a); desc = calc.max(desc, st.d); size = calc.max(size, st.l) }
            i += 1
          } else if k == 1 {
            frags.push((it.at(1), it.at(2), ws.at(i), true, it.at(5)))
            cur += ws.at(i).at(0)
            asc = calc.max(asc, st.a); desc = calc.max(desc, st.d); size = calc.max(size, st.l)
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
              if kind == 3 and it.at(2) == "" { kind = 2 }
              if kind == 3 {
                // Its first number has the decimal sign, or its end, at the stop.
                let (decimal, group) = it.at(2).clusters()
                let inner = digits + (group,) + if group == "\u{a0}" { (" ",) } else { () }
                // A number runs from left to right in any paragraph: how wide
                // the text is before it, and what is left of it after the sign.
                let (before, start, point, rest, open) = (0, 0, none, 0, 0)
                let digit = false
                let ended = false
                let over = false
                for j in range(i + 1, items.len()) {
                  let next = items.at(j)
                  if next.at(0) > 1 or over { break }
                  let text = next.at(2)
                  if not digit and point == none and not p.rtl and not text.contains(decimal) and not text.contains(regex("[0-9]")) {
                    before += ws.at(j).at(0)
                    continue
                  }
                  let st = styles.at(next.at(1))
                  for c in text.clusters() {
                    let a = calc.max(snap(o2p-advance(c, chars.at(str(next.at(1)) + c, default: 0), st), st) + st.t, 0)
                    // Digits have the direction of a number, whatever is beside them.
                    let turned = p.rtl and next.at(5) and c.match(o2p-letter) != none
                    if point == none {
                      ended = digit and c != decimal and c not in inner
                      if c == decimal or ended { point = before }
                    }
                    if point == none {
                      digit = digit or c in digits
                      before += a
                      if p.rtl and (turned or c not in inner and c.match(o2p-in-word) == none) { start = before }
                    } else {
                      if not p.rtl or turned or next.at(0) == 1 { over = true; break }
                      open += a
                      if c.match(o2p-in-word) != none { rest = open }
                    }
                  }
                }
                if p.rtl and (point == none and digit or ended or rest > 0) { point = start + rest }
                (kind, pos) = if point == none { (2, pos) } else { (4, pos - point) }
              }
              frags = ()
              cur = 0
              vis = 0
              asc = calc.max(asc, st.a); desc = calc.max(desc, st.d); size = calc.max(size, st.l)
              i += 1
            }
          } else {
            let j = i + 1
            // A mark that may hang needs no room at the end of a line.
            let need = if it.at(3) == 3 { 0 } else { ws.at(i).at(0) }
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
                let (end, rest) = related.at(i)
                need += rest
                j = end
              }
            }
            let (end-of-chain, rest) = chains.at(j - 1)
            need += rest
            j = end-of-chain
            let lead = if frags.len() > 0 { leads.at(pi).at(str(i), default: 0) } else { 0 }
            need += lead
            let fits(width) = not wrap or seg-x(kind, pos, prev, cur + width) + cur + width <= edge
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
                  let full = false
                  // The letter before, and what kerning takes back to it.
                  let before = none
                  let kern = 0
                  // A word may be broken over many lines: its letters are told
                  // apart once, and each line only looks at its own.
                  if letters-of != i { (letters, letters-of, letters-from) = (o2p-parts(st, it.at(2)), i, 0) }
                  for from in range(letters-from, letters.len(), step: 500) {
                    for c in letters.slice(from, calc.min(from + 500, letters.len())) {
                      let key = str(it.at(1)) + c
                      if key not in chars { chars.insert(key, if st.u { st.r } else { measure((st.i)(c)).width / 1pt }) }
                      let a = calc.max(snap(o2p-advance(c, chars.at(key), st), st) + st.t, 0)
                      kern = 0
                      if before != none and ws.at(i).len() == 2 and not (st.u or st.c or st.e == true) {
                        let key = str(it.at(1)) + before + "|" + c
                        kern = chars.at(key, default: none)
                        if kern == none {
                          kern = measure((st.i)(before + c)).width / 1pt - chars.at(str(it.at(1)) + before) - chars.at(str(it.at(1)) + c) - st.t
                          // More than that is no kerning, but letters joined.
                          if calc.abs(kern) > 0.25 * st.z { kern = 0 }
                          chars.insert(key, kern)
                        }
                      }
                      if not fits(used + kern + a) and (cur != 0 or part != "") { full = true; break }
                      part += c
                      used += kern + a
                      before = c
                      letters-from += 1
                    }
                    if full { break }
                  }
                  let rest = it.at(2).slice(part.len())
                  if part == "" {
                    end = 1
                  } else if rest != "" {
                    let left = ws.at(i).at(0) - used - if full { kern } else { 0 }
                    if st.c {
                      // Letters are not as wide alone as joined. How wide a
                      // rest is that fills more lines yet does not matter.
                      used = calc.max(measure((st.i)(part)).width / 1pt + st.t, 0)
                      if left < 2 * calc.max(limit, 0) + 2 * st.z { left = calc.max(measure((st.i)(rest)).width / 1pt + st.t, 0) }
                    }
                    take = (part, (used, ..ws.at(i).slice(1)))
                    items.at(i) = (0, it.at(1), rest, 1, it.at(4), it.at(5))
                    ws.at(i) = (left, ..ws.at(i).slice(1))
                  }
                }
              }
            }
            if end == 0 {
              let (t, m) = if take != none { take } else { (it.at(2), ws.at(i)) }
              if lead != 0 {
                frags.push((it.at(1), std.h(lead * 1pt), (lead, 0, 0, 0, 0), false, it.at(5)))
                cur += lead
              }
              frags.push((it.at(1), t, m, false, it.at(5)))
              if m.len() > 3 { tall = calc.max(tall, m.at(2) + 0.15 * st.z); deep = calc.max(deep, m.at(3)) }
              cur += m.at(0)
              vis = cur
              asc = calc.max(asc, st.a); desc = calc.max(desc, st.d); size = calc.max(size, st.l)
              if take != none { end = 1 } else { i += 1 }
            }
          }
        }
        if end > 0 {
          // Without wrapping, the spaces that end a line count towards it.
          if not wrap { vis = cur }
          if end == 1 and i < items.len() and items.at(i).at(3) == 2 and frags.len() > 0 {
            let s = o2p-letter-style(styles, frags)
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
            stretch: p.al == 3 and (end < 3 or p.fi == 2) and segs.len() == 1 + int(marked and lines.len() == of-before),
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
// `pieces` are its parts: from, to and the number of the style in `styles`.
// Neighbours of one kind share one rule, which averages what their fonts ask
// for by their widths.
#let o2p-pptx-rules(styles, pieces, y) = {
  for slot in ("ru", "rs") {
    let groups = ()
    for (from, to, s) in pieces.filter(p => p.at(1) > p.at(0)).sorted(key: p => p.at(0)) {
      let rule = styles.at(str(s)).at(slot)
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
      place(std.top + left, (styles.at(str(s)).i)(context {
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
    let s = o2p-letter-style(styles, frags)
    let st = styles.at(s)
    let mark = measure((st.i)("…")).width / 1pt + st.t
    let cut = ()
    for (fs, t, m, space, back) in frags {
        // Maths, kerning and joined clusters stay whole.
        if m.len() > 2 or styles.at(fs).c and not space { cut.push((fs, t, m, space, back)); continue }
      let fst = styles.at(fs)
      let parts = o2p-parts(fst, t)
      for c in parts {
        cut.push((fs, c, (if space { m.at(0) / parts.len() } else if fst.u { fst.r + fst.t } else { measure((fst.i)(c)).width / 1pt + m.at(1) }, m.at(1)), space, back))
      }
    }
    let used = cut.map(f => f.at(2).at(0)).sum(default: 0)
    for f in cut.rev() {
      let room = last.limit + 0.02 - x - mark
      if not f.at(3) and used <= room { break }
      let (fs, t, m, space, back) = cut.pop()
      used -= m.at(0)
      let fst = styles.at(fs)
      if m.len() > 2 or not fst.c or space or used >= room { continue }
      // The word that crosses the edge gives up its last letters.
      let part = ""
      let a = 0
      for c in o2p-joined-clusters(t) {
        a += measure((fst.i)(c)).width / 1pt + fst.t
        if used + a > room { break }
        part += c
      }
      if part == "" { continue }
      let a = calc.max(measure((fst.i)(part)).width / 1pt + fst.t, 0)
      if used + a > room { continue }
      cut.push((fs, part, (a, m.at(1)), space, back))
      used += a
      break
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

  // Columns are filled one after another. Where the box is too low for that,
  // they become as high as it takes to share the lines, and higher by a share
  // of those left over until none are.
  let col-lines = (lines,)
  if cols > 1 {
    let split(height) = {
      let first = 0
      let y = 0
      for (i, l) in lines.enumerate() {
        let need = l.adv + if i > first or l.outer { l.before } else { 0 }
        if i > first and y + need > height + eps { (lines.slice(first, i),); first = i; y = 0; need = l.adv + if l.outer { l.before } else { 0 } }
        y += need
      }
      (lines.slice(first),)
    }
    col-lines = split(h)
    let height = h
    for turn in range(60) {
      if col-lines.len() <= cols { break }
      let share = o2p-pptx-height(lines) / cols
      let left = o2p-pptx-height(col-lines.slice(cols).join()) / cols
      height = if turn == 0 and share > h { share } else { height + left * calc.max(turn - 20, 1) }
      col-lines = split(height)
    }
    if col-lines.len() > cols { col-lines = lines.chunks(calc.ceil(lines.len() / cols)) }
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
      // The styles of this line alone, by number: Typst hashes all that a
      // function takes or holds, and the whole list for every line is slow.
      let own = (:)
      for (_, frags, _, tab) in l.segs {
        for f in frags { own.insert(str(f.at(0)), styles.at(f.at(0))) }
        if tab != none { own.insert(str(tab), styles.at(tab)) }
      }
      for (si, (x, frags, width, tab)) in l.segs.enumerate() {
        // To fill the line: `extra` goes to every space, a share `ease` of what
        // it lacks to half an em too, and `gap` after every letter and space.
        let extra = 0
        let ease = 0
        let gap = 0
        let trailing = frags.rev().position(f => not f.at(3))
        let last = if trailing == none { 0 } else { frags.len() - trailing }
        if l.stretch and si + 1 == l.segs.len() {
          let seen = frags.slice(0, last)
          let spaces = seen.filter(f => f.at(3))
          let room = calc.max(limit - l.end, 0)
          let joined = seen.any(f => own.at(str(f.at(0))).c)
          if not joined and (l.fi == 2 or l.fi == 0 and seen.any(f => own.at(str(f.at(0))).e == true)) {
            let lack = spaces.map(f => calc.max(f.at(1).len() * own.at(str(f.at(0))).z / 2 - f.at(2).at(0), 0)).sum(default: 0)
            if lack > 0 { ease = calc.min(room / lack, 1) }
            let gaps = seen.map(f => o2p-pptx-count(f, own)).sum(default: 0) - 1
            if gaps > 0 { gap = (room - ease * lack) / gaps } else { x += room / 2 }
          } else if spaces.len() > 0 {
            extra = room / spaces.map(f => f.at(1).len()).sum()
          } else if l.fi == 2 {
            // Nothing can give: distributed text stands in the middle, and
            // justified text where it starts.
            x += room / 2
          }
        }
        let space-width(f) = {
          let a = f.at(2).at(0) / f.at(1).len()
          a + extra + gap + ease * calc.max(own.at(str(f.at(0))).z / 2 - a, 0)
        }
        let widths = frags.enumerate().map(((fi, f)) => {
          if f.at(3) { f.at(1).len() * space-width(f) } else {
            f.at(2).at(0) + gap * (o2p-pptx-count(f, own) - int(fi + 1 == last))
          }
        })
        let body(from, to, back) = {
          box(width: 0pt, height: l.asc * 1pt)
          // What has one style is set together, but each emoji is a picture of
          // its own.
          let runs = ()
          for fi in range(from, to) {
            let s = frags.at(fi).at(0)
            if runs.len() == 0 or runs.last().at(0) != s or own.at(str(s)).e == none { runs.push((s, fi, fi)) }
            runs.last().at(2) += 1
          }
          for (s, start, end) in runs {
            let st = own.at(str(s))
            let run = {
              for fi in range(start, end) {
                let (_, t, m, space, _) = frags.at(fi)
                if space {
                  text(tracking: 0pt, spacing: space-width(frags.at(fi)) * 1pt, t)
                } else if st.e == none and m.len() == 2 {
                  // It is as large as ever: what follows it comes after.
                  t
                } else if m.len() > 3 {
                  o2p-pptx-math(t)
                } else if m.len() > 2 {
                  for c in t.clusters() {
                    let a = o2p-advance(c, measure((st.i)(c)).width / 1pt, st)
                    box(width: (calc.max(a + st.t, 0) + gap) * 1pt, c)
                  }
                } else if st.u {
                  for c in o2p-joined-clusters(t) {
                    if c == "…" { text(c); continue }
                    // Turned about its corner: the middle of a box of no height is not its own.
                    box(width: (st.r + gap) * 1pt, height: 0pt, place(top + left, dy: (st.r - st.x) * 1pt, rotate(-90deg, origin: top + left, box(width: st.r * 1pt, height: st.r * 1pt, align(std.center, text(top-edge: st.b * 1pt, bottom-edge: (st.b - st.r) * 1pt, c))))))
                  }
                } else if st.k {
                  box(skew(ax: -18.778deg, origin: bottom + left, text(tracking: (m.at(1) + gap) * 1pt, bottom-edge: "baseline", t)))
                } else {
                  text(tracking: (m.at(1) + gap) * 1pt, t)
                }
                let fi = fi + 1
                // Typst adds no tracking after the last glyph of an item.
                if not space and m.len() == 2 and st.e != none {
                  let spaced = if st.w > 1 or st.v != none { m.at(1) } else { st.t }
                  let after = spaced + (if st.u or fi >= last { 0 } else { gap })
                  // Even nothing keeps the next item from being kerned with it.
                  if after != 0 or t != "" and fi < to and frags.at(fi).at(2).len() == 2 and not frags.at(fi).at(3) { std.h(if after == 0 { 0.0001pt } else { after * 1pt }) }
                }
              }
            }
            // Typst mixes up what it sets right to left without kerning.
            (st.o)((st.i)(if back { text(kerning: true, run) } else { run }))
            if st.e == none and frags.at(start).at(2).len() == 2 {
              let after = frags.at(start).at(2).at(1) + (if end >= last { 0 } else { gap })
              if after != 0 { std.h(after * 1pt) }
            }
          }
        }
        // The stretches that run one way each. The spaces after the last word
        // follow the paragraph.
        let runs-back(fi) = if fi < last { frags.at(fi).at(4) } else { l.rtl }
        let stretches = ()
        for fi in range(frags.len()) {
          let back = runs-back(fi)
          if stretches.len() == 0 or stretches.last().at(0) != back { stretches.push((back, fi, fi, 0)) }
          stretches.last().at(2) += 1
          stretches.last().at(3) += widths.at(fi)
        }
        let done = 0
        for (back, from, to, across) in stretches {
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
              body(from, to, back)
            }))
          done += across
        }
        if tab != none {
          let (start, end) = (dx + x + done, dx + l.segs.at(si + 1).at(0))
          pieces.push(if l.rtl {
            let edge = 2 * ci * (w + column-gap) + w
            (edge - end, edge - start, tab)
          } else { (start, end, tab) })
        }
      }
      o2p-pptx-rules(own, pieces, top-y + l.drop)
      y += l.adv
    }
  }
}

#let o2p-pptx-body(styles, w, h, paras, anchor: 0, center: false, wrap: true, cols: 1, gap: 0, back: false, over: 0) = context {
  let lines = o2p-pptx-lines(styles, w, paras, wrap)
  if over > 0 and cols == 1 { lines = o2p-pptx-cut(styles, h, lines, over == 2) }
  o2p-pptx-place(styles, w, h, lines, anchor: anchor, center: center, wrap: wrap, cols: cols, gap: gap, back: back)
}
