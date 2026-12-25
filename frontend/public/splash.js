(function () {
  function draw(shapes) {
    return '<svg>' + shapes + '</svg>';
  }
  function joint(name, inner) {
    return '<div class="j j-' + name + '">' + inner + '</div>';
  }
  function limb(length, top, bottom) {
    var a = top / 2;
    var b = bottom / 2;
    return 'M' + -a + ' 0A' + a + ' ' + a + ' 0 0 1 ' + a + ' 0L' + b + ' ' + length + 'A' + b + ' ' + b + ' 0 0 1 ' + -b + ' ' + length + 'Z';
  }
  var hand = 'M-3 0Q-4.6 4 -3.4 7.4Q-2.4 9.6 .4 9.4L1.2 14.6Q2.4 15.6 3.2 14.4L3.4 6Q4 2 3 0Z';
  function arm(upper, fore, glove) {
    return joint(upper, draw('<path class="s" d="' + limb(25, 9.5, 8) + '"/>') + joint(fore + ' below-arm', draw('<path class="s" d="' + limb(20, 8, 6.4) + '"/><path class="' + (glove ? 'w glove' : 's') + '" transform="translate(0 20)" d="' + hand + '"/>')));
  }
  function leg(thigh, shin, foot) {
    var shoe = 'M-4.6 -4L4 -4Q7 -1 12.6 .6Q16.4 2 15.6 5L-5.4 5Q-6.4 0 -4.6 -4Z';
    return joint(thigh, draw('<path class="s" d="' + limb(37, 14, 11.4) + '"/>') + joint(shin + ' below-leg', draw('<path class="w" d="' + limb(35, 6.4, 6) + '"/><path class="s" d="' + limb(25, 11.4, 9.6) + '"/>') + joint(foot + ' below-shin', draw('<path class="s" d="' + shoe + '"/>'))));
  }
  var body = '<path class="s" d="M-12.5 7L-9.6 -15Q-16.5 -34 -14 -44Q-8 -49.5 0 -49.5Q8 -49.5 14 -44Q16.5 -34 9.6 -15L12.5 7Q0 10 -12.5 7Z"/><path class="w" d="M-4.4 -49L0 -20L4.4 -49Z"/><path class="s" d="M-1.3 -48L0 -28L1.3 -48Z"/>';
  var rim = [[-7.7, -11.6, 4.6], [-11.5, -13.1, 4], [-13.4, -16.5, 4.9], [-14.3, -20.3, 4.2], [-14.1, -24.2, 4.6], [-12.8, -27.9, 4], [-10.5, -31.1, 4.9], [-7.3, -33.6, 4.2], [-3.6, -35.2, 4.6], [0.4, -35.7, 4], [4.4, -35.2, 4.9], [8.1, -33.6, 4.2], [11.3, -31.1, 4.6], [13.6, -27.9, 4], [14.9, -24.2, 4.9], [15.1, -20.3, 4.2], [14.2, -16.5, 4.6], [12.3, -13.1, 4], [8.5, -11.6, 4.9]];
  var hair =
    '<g class="afro"><circle cx="0.4" cy="-21.5" r="14.6"/>' +
    rim
      .map(function (c) {
        return '<circle cx="' + c[0] + '" cy="' + c[1] + '" r="' + c[2] + '"/>';
      })
      .join('') +
    '</g><path class="curl" d="M-11.8 -11.7q0.6 -2.4 2.1 -1.2t-0.7 1.7M-14.6 -15.7q0.6 2.4 2.4 1.2t-0.8 -1.7M-15.9 -22.6q0.7 -2.4 2.6 -1.2t-0.9 1.7M-14.9 -26.4q0.6 -2.4 2.3 -1.2t-0.8 1.7M-11.8 -31.6q0.6 -2.4 2.4 -1.2t-0.8 1.7M-5.4 -35.4q0.5 -2.4 2.0 -1.2t-0.7 1.7M-0.8 -36.1q0.6 -2.4 2.4 -1.2t-0.8 1.7M4.5 -35.0q0.6 -2.4 2.2 -1.2t-0.7 1.7M7.6 -33.0q0.7 2.4 2.6 1.2t-0.9 -1.7M12.0 -27.9q0.6 2.4 2.4 1.2t-0.8 -1.7M13.3 -22.2q0.7 -2.4 2.5 -1.2t-0.8 1.7M12.6 -16.7q0.6 2.4 2.4 1.2t-0.8 -1.7M10.7 -13.1q0.7 -2.4 2.5 -1.2t-0.8 1.7M-10.8 -21.0q0.6 2.4 2.3 1.2t-0.8 -1.7M-9.3 -26.9q0.7 2.4 2.6 1.2t-0.9 -1.7M-4.7 -30.5q0.7 -2.4 2.5 -1.2t-0.8 1.7M1.2 -30.8q0.6 2.4 2.2 1.2t-0.7 -1.7M7.1 -26.3q0.7 2.4 2.5 1.2t-0.8 -1.7M8.6 -20.8q0.5 2.4 2.0 1.2t-0.7 -1.7M-4.8 -18.4q0.7 2.4 2.6 1.2t-0.9 -1.7M-4.7 -24.5q0.7 2.4 2.5 1.2t-0.8 -1.7M2.0 -24.9q0.6 2.4 2.2 1.2t-0.7 -1.7M2.3 -18.5q0.6 -2.4 2.3 -1.2t-0.8 1.7"/>';
  var head = '<path class="face" d="M-3.4 3L-3.4 -8L3.4 -8L3.4 3Z"/>' + hair + '<path class="face" d="M-7 -19Q-7.8 -10.6 -4.4 -6.4Q0 -2.6 4.4 -6Q8 -10.4 7.6 -19Q.4 -23 -7 -19Z"/><ellipse class="hole" cx="-2.6" cy="-14" rx="2.1" ry="2.4"/><ellipse class="hole" cx="4" cy="-13.8" rx="1.7" ry="2"/><path class="hole" d="M-2.8 -8.4L4 -8L3.2 -5.8L1.2 -6.8L-.4 -5.6L-2 -6.4Z"/>';
  var rags = '<path class="s" d="M-12.5 5L-9.6 -15Q-16.5 -34 -14 -44Q-8 -49.5 0 -49.5Q8 -49.5 14 -44Q16.5 -34 9.6 -15L12.5 5L9.5 12L6.5 6L3 14L0 7L-4 12L-7 6L-10 13Z"/><path class="hole" d="M4 -32L9 -29L6 -25L3 -27ZM-8 -20L-4 -18L-7 -13Z"/><path class="w" d="M-4.4 -49L-1 -36L1 -39L4.4 -49Z"/>';
  var skull = '<path class="s" d="M-3 3L-3.4 -8L3.4 -8L3 3Z"/><path class="s" d="M-8.4 -19Q-9 -11 -5.6 -8.4L-5 -3.8Q0 -1.6 5 -3.8L5.6 -8.4Q9 -11 8.4 -19Q7 -27 0 -27Q-7 -27 -8.4 -19Z"/><path class="s" d="M-8.6 -17L-11.4 -21L-8.8 -22.4L-10.4 -27.6L-5.6 -26.4L-4.8 -31L-1 -27.6L2.6 -31.4L4.4 -26.8L9 -28.6L8.4 -23L11.4 -20.4L8.4 -17Z"/><ellipse class="hole" cx="-3.3" cy="-15.4" rx="2.3" ry="2.7"/><ellipse class="hole" cx="3.5" cy="-15" rx="1.8" ry="2.1"/><path class="hole" d="M-3.4 -8.4L3.8 -7.6L3 -5L.8 -6L-.8 -4.8L-2.6 -5.8Z"/>';
  function person(kind, glove, x, size, delay) {
    var coat = glove ? body : rags;
    var face = glove ? head : skull;
    var inner = joint('p', leg('n', 'o', 'q') + joint('t under', arm('d', 'e', false)) + leg('k', 'l', 'm') + joint('t', joint('b', draw(coat)) + joint('h over', draw(face)) + arm('a', 'c', glove)));
    return '<div class="place' + (glove ? ' enters' : '') + '" data-place="' + [x, size, delay].join(' ') + '"><div class="spot ' + kind + '">' + inner + '</div></div>';
  }
  function carve(words, h, kind) {
    return (
      '<g class="' + kind + '">' +
      words
        .map(function (word, i) {
          return '<text y="' + (Math.round(-h * 0.5) + i * 8.4 - (words.length - 1) * 4.2) + '">' + word + '</text>';
        })
        .join('') +
      '</g>'
    );
  }
  function grave(x, y, half, shapes) {
    var size = Math.round((y - 84) * 0.98) / 100;
    var mound = '<path class="hill" transform="scale(' + size + ')" d="M' + [-half * 2.1, 9] + 'Q' + [-half * 1.2, -2.5, 0, -2.5] + 'Q' + [half * 1.2, -2.5, half * 2.1, 9] + 'Z"/>';
    return '<div class="grave" data-place="' + [x, y].join(' ') + '">' + draw('<g transform="scale(' + size + ')">' + shapes + '</g>' + mound) + '</div>';
  }
  function stone(x, y, w, h, tilt, words, square) {
    var a = w / 2;
    var top = square ? 'L' + -a + ' ' + (6 - h) + 'Q' + -a + ' ' + -h + ' ' + (6 - a) + ' ' + -h + 'L' + (a - 6) + ' ' + -h + 'Q' + a + ' ' + -h + ' ' + a + ' ' + (6 - h) : 'L' + -a + ' ' + (a - h) + 'A' + a + ' ' + a + ' 0 0 1 ' + a + ' ' + (a - h);
    var shape = 'M' + -a + ' 5' + top + 'L' + a + ' 5Z';
    var text = words ? carve(words[0], h, 'asleep') + carve(words[1], h, 'awake') : '<path class="marks" stroke-width="2.4" d="' + tidy(scribble(0, -h * 0.68, a * 1.1, 6.4, 3)) + '"/>';
    return grave(x, y, a, '<g transform="rotate(' + tilt + ')"><path class="stone" d="' + shape + '"/>' + text + '</g>');
  }
  function cross(x, y, tilt) {
    return grave(x, y, 9, '<path class="stone" transform="rotate(' + tilt + ')" d="M-4 5L-4 -28L-16 -28L-16 -36L-4 -36L-4 -50L4 -50L4 -36L16 -36L16 -28L4 -28L4 5Z"/>');
  }
  function between(from, to) {
    return Math.round((from + Math.random() * (to - from)) * 100) / 100;
  }
  function shuffle(list) {
    for (var i = list.length - 1; i > 0; i--) {
      var k = Math.floor(Math.random() * (i + 1));
      var kept = list[i];
      list[i] = list[k];
      list[k] = kept;
    }
    return list;
  }
  function layer(name, inner) {
    return '<div class="layer ' + name + '">' + inner + '</div>';
  }
  function hill(d) {
    return draw('<path class="hill" d="M-30 ' + d + 'L790 190L-30 190Z"/>');
  }
  function scribble(x, y, half, line, count) {
    var d = '';
    for (var i = 0; i < count; i++) {
      var width = half * between(0.75, 1.35);
      var at = x - width / 2;
      var end = x + width / 2;
      while (end - at > 0.2) {
        var word = Math.min(end - at, half * between(0.22, 0.6));
        d += 'M' + [at, y + i * line] + 'h' + word;
        at += word + half * 0.13;
      }
    }
    return d;
  }
  function tidy(d) {
    return d.replace(/-?\d+(\.\d+)?e-\d+|-?\d+\.\d+/g, function (n) {
      return String(Math.round(n * 10) / 10);
    });
  }
  function row(name, y, size, gap) {
    var d = '';
    var marks = '';
    for (var x = -24 + between(0, gap); x < 784; x += gap * (Math.random() < 0.12 ? between(1.8, 2.8) : between(0.55, 1.4))) {
      var tall = size * between(0.7, 1.3);
      var half = size * between(0.3, 0.46);
      var foot = y + 5 * Math.sin(x / 95) + between(-1.5, 1.5);
      var lean = between(-1.4, 1.4) * (size / 12);
      var kind = Math.random();
      if (kind >= 0.2 && size > 7) marks += scribble(x + lean * 0.8, foot - tall * 0.66, half * 1.15, size * 0.19, size > 10 ? 3 : 2);
      if (kind < 0.2) {
        var arm = tall * 0.68;
        var thick = Math.max(0.7, size * 0.09);
        d += 'M' + [x - thick, foot + 6] + 'L' + [x - thick + lean, foot - tall] + 'h' + thick * 2 + 'L' + [x + thick, foot + 6] + 'ZM' + [x - half + lean * 0.7, foot - arm] + 'h' + half * 2 + 'v' + thick * 2 + 'h' + -half * 2 + 'Z';
      } else if (kind < 0.42) {
        d += 'M' + [x - half, foot + 6] + 'L' + [x - half + lean, foot - tall] + 'h' + half * 2 + 'L' + [x + half, foot + 6] + 'Z';
      } else {
        d += 'M' + [x - half, foot + 6] + 'L' + [x - half + lean, foot - tall + half] + 'a' + [half, half] + ' 0 0 1 ' + half * 2 + ' 0L' + [x + half, foot + 6] + 'Z';
      }
    }
    return draw('<path class="row ' + name + '" d="' + tidy(d) + '"/>' + (marks ? '<path class="marks ' + name + '" stroke-width="' + Math.round(size * 7) / 100 + '" d="' + tidy(marks) + '"/>' : ''));
  }
  function night() {
    function stars(count, small, big) {
      var d = '';
      for (var i = 0; i < count; i++) {
        var size = between(small, big);
        d += 'M' + [between(10, 750), 4 + Math.pow(Math.random(), 1.4) * 78] + 'm' + [-size, 0] + 'a' + [size, size] + ' 0 1 0 ' + size * 2 + ' 0a' + [size, size] + ' 0 1 0 ' + -size * 2 + ' 0Z';
      }
      return draw('<path d="' + d.replace(/-?\d+\.\d+/g, function (n) { return String(Math.round(n * 100) / 100); }) + '"/>');
    }
    var glints = '';
    for (var i = 0; i < 4; i++) {
      var long = between(2.6, 4.4);
      glints += float('glow', between(30, 730), between(8, 62), -between(0, 4), draw('<path transform="scale(' + long + ')" d="M0 -1Q.12 -.12 1 0Q.12 .12 0 1Q-.12 .12 -1 0Q-.12 -.12 0 -1Z"/>'));
    }
    var size = between(15, 19);
    var moon = '<path transform="rotate(' + between(-32, -14) + ')" d="M0 ' + -size + 'A' + [size, size] + ' 0 0 1 0 ' + size + 'A' + [size * 3, size * 3] + ' 0 0 0 0 ' + -size + 'Z"/>';
    return (
      '<div class="stars">' + stars(46, 0.35, 0.75) + '</div><div class="stars twinkle">' + stars(16, 0.6, 1.1) + '</div><div class="stars twinkle late">' + stars(16, 0.6, 1.1) + '</div>' +
      glints +
      float('shooting', between(180, 620), between(6, 26), between(1, 5), draw('<path d="M0 0L-26 -9"/>')) +
      float('moon', between(540, 680), between(38, 48), 0, '<div class="halo"></div>' + draw(moon))
    );
  }
  function dancers() {
    return person('crew', false, -238, 0.84, 0) + person('crew', false, -121, 0.88, 0.05) + person('crew', false, 124, 0.85, 0.03) + person('crew zombie', false, 241, 0.88, 0) + person('lead', true, 0, 1, 0);
  }
  function graveyard() {
    var carvings = [
      ['EXPIRED', 'RENEWED'],
      ['JUST RESTING', 'NOT RESTING'],
      ['501 NOT IMPLEMENTED', '200 OK'],
      ['BRB', 'BACK'],
      ['TIMED OUT', 'ONE MORE TRY'],
      ['R.I.P.', 'R.I.P.?'],
      ['PAUSED', 'RESUMED'],
      ['410 GONE', 'HERE AGAIN'],
      ['AFK', 'HI'],
      ['0 SEEDS', '1 SEED'],
      ['DEAD LINK', 'ALIVE'],
      ['STUCK AT 99%', '100%'],
      ['SLEEP MODE', 'AWAKE'],
      ['OFFLINE', 'ONLINE'],
      ['DISK FULL', 'STILL ROOM'],
      ['LOW BATTERY', 'CHARGED'],
      ['418 TEAPOT', 'MORE TEA'],
      ['403 KEEP OUT', 'COME IN'],
      ['503 TRY LATER', 'NOW'],
      ['LAST SEEN 1999', 'SEEN TODAY'],
      ['BUFFERING', 'PLAYING'],
      ['LOST PACKET', 'FOUND'],
      ['NO SIGNAL', 'FULL BARS'],
      ['DO NOT DISTURB', 'TOO LATE'],
      ['UNDER REPAIR', 'FIXED'],
      ['CTRL Z', 'UNDONE'],
      ['BAD SECTOR', 'GOOD SECTOR'],
      ['QUEUED', 'MY TURN'],
      ['RATIO 0.0', 'RATIO 1.0'],
      ['GAME OVER', 'NEW GAME'],
      ['CLOSED', 'OPEN'],
      ['SEE YOU', 'HELLO'],
      ['GRAVE DANGER', 'SAFE NOW'],
      ['BEREFT OF LIFE', 'FULL OF LIFE'],
      ['DEAD DUDE?', 'NOPE'],
      ['CEASED TO EXIST', 'EXISTS AGAIN']
    ];
    var last = [];
    try {
      last = JSON.parse(localStorage.getItem('mdm-graves') || '[]');
    } catch (e) {
      last = [];
    }
    var chosen = shuffle(
      carvings.filter(function (c) {
        return !Array.isArray(last) || last.slice(0, 24).indexOf(c[0]) < 0;
      })
    ).slice(0, 5);
    try {
      localStorage.setItem('mdm-graves', JSON.stringify(chosen.map(function (c) { return c[0]; }).concat(Array.isArray(last) ? last : []).slice(0, 24)));
    } catch (e) {
      last = [];
    }
    var crowd =
      layer('horizon', hill('94Q120 84 260 89Q420 78 560 87Q680 82 790 92') + row('r1', 89, 5, 9) + row('r2', 95, 7.5, 13) + hill('99Q140 91 300 96Q460 88 600 95Q700 91 790 98')) +
      layer('distant', row('r3', 102, 10, 18) + row('r4', 109, 13, 25) + hill('114Q90 103 210 109Q380 95 540 106Q660 100 790 113'));
    var plots = [between(60, 230), between(280, 480), between(530, 700)];
    var placed = [];
    function spot(low, high, wide, open) {
      var best = null;
      for (var i = 0; i < 40; i++) {
        var y = Math.round(between(low, high));
        var x = Math.random() < 0.55 ? plots[Math.floor(Math.random() * 3)] + (Math.random() + Math.random() - 1) * 95 : between(24, 736);
        var half = (wide / 2) * ((y - 84) / 102);
        var room = Infinity;
        placed.forEach(function (other) {
          var apart = Math.abs(other.x - x) - other.half - half;
          if (open || other.open || Math.abs(other.y - y) < 11) room = Math.min(room, apart - (other.open && y > other.y ? 6 : 0));
        });
        if (x < 24 || x > 736) room -= 200;
        if (!best || room > best.room) best = { x: Math.round(x), y: y, half: half, room: room, open: open };
        if (room > between(1, 16)) break;
      }
      placed.push(best);
      return best;
    }
    var graves = chosen.map(function (pair) {
      var words = pair.map(function (text) {
        return text.split(' ');
      });
      var longest = Math.max.apply(null, words[0].concat(words[1]).map(function (word) { return word.length; }));
      var w = Math.max(34, longest * 6.1 + 8);
      var h = w > 56 ? between(40, 48) : between(42, 56);
      var at = spot(134, 161, w, true);
      return { y: at.y, html: stone(at.x, at.y, w, h, between(-8, 8), words, w > 56 || Math.random() < 0.35) };
    });
    [[118, 128, 8], [131, 146, 7], [150, 162, 4]].forEach(function (band) {
      for (var i = 0; i < band[2]; i++) {
        var plain = Math.random() < 0.28;
        var w = plain ? 32 : between(30, 48);
        var at = spot(band[0], band[1], w, false);
        var tilt = Math.random() < 0.2 ? between(9, 15) * (Math.random() < 0.5 ? -1 : 1) : between(-6, 6);
        graves.push({ y: at.y, html: plain ? cross(at.x, at.y, tilt) : stone(at.x, at.y, w, between(34, 56), tilt, null, Math.random() < 0.35) });
      }
    });
    graves.sort(function (a, b) {
      return a.y - b.y;
    });
    function standing(from, to) {
      return graves
        .filter(function (one) {
          return one.y >= from && one.y < to;
        })
        .map(function (one) {
          return one.html;
        })
        .join('');
    }
    return (
      '<div class="yard">' +
      night() +
      crowd +
      layer('far', hill('122Q90 108 210 115Q380 102 540 113Q660 106 790 120') + standing(0, 130)) +
      '<div class="fog"></div>' +
      layer('middle', hill('135Q70 122 180 128Q330 117 450 127Q600 120 790 136') + standing(130, 148)) +
      '<div class="fog late"></div>' +
      layer('near', hill('155Q50 141 150 147Q250 137 340 142Q470 135 560 144Q660 139 790 154') + standing(148, 200)) +
      '</div>'
    );
  }
  function float(name, x, y, late, inner) {
    return '<div class="float ' + name + '" data-place="' + [x, y, late].join(' ') + '">' + inner + '</div>';
  }
  function mountains(name, base, low, high, wide) {
    var left = [-50, base - between(2, low * 0.4)];
    var d = 'M-50 ' + (base + 4) + 'L' + left;
    var shade = '';
    var snow = '';
    while (left[0] < 800) {
      var tall = Math.random() < 0.45 ? between((low + high) / 2, high) : between(low, (low + high) / 2);
      var top = [left[0] + wide * between(0.35, 0.75), base - tall];
      var right = [top[0] + wide * between(0.35, 0.75), base - between(2, low * 0.5)];
      var on = function (side, part, down) {
        return [top[0] + (side[0] - top[0]) * part, top[1] + (side[1] - top[1]) * part + (down || 0)];
      };
      var ridge = between(-0.12, 0.2);
      d += 'L' + on(left, 0.55, between(-3, 3)) + 'L' + top + 'L' + on(right, 0.5, between(-3, 3)) + 'L' + right;
      shade += 'M' + top + 'L' + on(right, 0.5) + 'L' + right + 'L' + [right[0], base + 4] + 'L' + [top[0] + tall * ridge, base + 4] + 'L' + [top[0] + tall * 0.1, top[1] + tall * 0.45] + 'Z';
      if (tall > (low + high) / 2) {
        snow += 'M' + top + 'L' + on(left, 0.3) + 'L' + on(left, 0.17, tall * 0.06) + 'L' + on(left, 0.1, tall * 0.2) + 'L' + [top[0], top[1] + tall * 0.17] + 'L' + on(right, 0.12, tall * 0.18) + 'L' + on(right, 0.2, tall * 0.05) + 'L' + on(right, 0.32) + 'Z';
      }
      left = right;
    }
    return draw('<path class="' + name + '" d="' + tidy(d) + 'L' + [Math.round(left[0]), base + 4] + 'Z"/><path class="shade" d="' + tidy(shade) + '"/><path class="snow" d="' + tidy(snow) + '"/>');
  }
  function waves(y, wide, high, gap) {
    var d = '';
    for (var x = -70 + between(0, gap); x < 830; x += wide + gap * between(0.4, 1.8)) {
      var w = wide * between(0.6, 1.3);
      d += 'M' + [x, y + between(-1.5, 1.5) * high] + 'q' + [w / 4, -high * 2, w / 2, 0] + 't' + [w / 2, 0];
    }
    return '<div class="wave" data-place="' + [0, 0, -between(0, 9)].join(' ') + '">' + draw('<path stroke-width="' + Math.round(high * 60) / 100 + '" d="' + tidy(d) + '"/>') + '</div>';
  }
  function swell(y, length, high, name) {
    var top = 'M' + [-2 * length, 0];
    for (var x = -2 * length; x < 780 + length; x += length) top += 'q' + [length / 4, -high * 2, length / 2, 0] + 't' + [length / 2, 0];
    return (
      '<div class="wave swell ' + name + '" data-place="' + [0, y, -between(0, 9), length].join(' ') + '"><div class="roll">' +
      draw('<path class="body" d="' + top + 'V90H' + -2 * length + 'Z"/><path class="crest" stroke-width="' + Math.round(high * 45) / 100 + '" d="' + top + '"/>') +
      '</div></div>'
    );
  }
  function cloud(kind, at, y, size) {
    return '<div class="float cloud ' + kind + '" data-place="' + [-70, y, 0, Math.round(at * 1000) / 1000].join(' ') + '">' + draw('<path transform="scale(' + size + ')" d="M-30 6A8 8 0 0 1 -26 -8A13 13 0 0 1 -3 -15A15 15 0 0 1 22 -7A7.5 7.5 0 0 1 28 6Z"/>') + '</div>';
  }
  function man(x, y) {
    var steps = '';
    for (var at = 34, i = 0; at < x + 30; at += between(8.5, 10.5), i++) steps += 'M' + [-at, (i % 2 ? 1.6 : -1.6) + Math.sin(at / 38) * 2.4] + 'h3.6';
    function sides(draws) {
      return '<g>' + draws + '</g><g transform="scale(-1 1)">' + draws + '</g>';
    }
    return (
      draw('<path class="steps" transform="translate(' + [x, y + 2] + ')" d="' + tidy(steps) + '"/><ellipse class="under-him" cx="' + x + '" cy="' + y + '" rx="25" ry="2.8"/>') +
      '<div class="float man" data-place="' + [x, y, 0].join(' ') + '">' +
      draw('<g transform="scale(.84)">' + sides('<path class="limb back" stroke-width="8" d="M7 -7L19.5 -18.5L15.5 -3.4"/><path class="shoe" d="M10.6 .2Q10.4 -4.4 15.4 -4.6Q20.6 -4.4 20.6 .2Z"/>') + '</g>') +
      '<div class="breath">' +
      draw('<g transform="scale(.84)">' + sides('<path class="gap" d="M9.4 -28Q15.4 -26.6 18.4 -21.4"/><path class="sleeve" d="M9.4 -28Q15.4 -26.6 18.4 -21.4"/><path class="hand" d="M16.6 -21.6Q19 -24.4 22.4 -21.8Q24 -18.6 22.2 -16.6Q19.6 -17.4 17.4 -18.6Z"/>') + '<path class="coat" d="M-13 .6Q-15 -11 -12.8 -21Q-12.4 -31 -4.4 -33.8L4.4 -33.8Q12.4 -31 12.8 -21Q15 -11 13 .6Q0 3 -13 .6Z"/><path class="fold" d="M0 -30Q-1.2 -18 .4 -7M-8.6 -5.4Q0 -3.6 8.6 -5.4"/><path class="skin back" d="M-3 -32.6L-2.8 -39L2.8 -39L3 -32.6Q0 -31 -3 -32.6Z"/><path class="skin back" d="M-7.6 -45.4Q-8.8 -46.4 -8.4 -43.6Q-8 -41.4 -6.6 -41.4L6.6 -41.4Q8 -41.4 8.4 -43.6Q8.8 -46.4 7.6 -45.4Z"/><path class="hair" d="M-6.8 -44Q-7.6 -53.4 0 -53.8Q7.6 -53.4 6.8 -44Q6.2 -38.4 3.2 -37.6Q0 -36.6 -3.2 -37.6Q-6.2 -38.4 -6.8 -44Z"/></g>') +
      '</div></div>'
    );
  }
  function seaside() {
    var sun = [between(330, 500), between(34, 44)];
    var size = between(15, 19);
    var rays = '';
    for (var i = 0; i < 12; i++) {
      var turn = (i * Math.PI) / 6;
      var long = size + (i % 2 ? 8 : 11);
      rays += 'M' + [Math.cos(turn) * (size + 4), Math.sin(turn) * (size + 4)] + 'L' + [Math.cos(turn) * long, Math.sin(turn) * long];
    }
    function glitter(late) {
      var d = '';
      for (var y = 109; y < 150; y += between(2.5, 5)) {
        var w = 3 + (y - 104) * between(0.12, 0.42);
        d += 'M' + [sun[0] + (y - 100) * between(-0.4, 0.4) - w / 2, y] + 'h' + w;
      }
      return '<div class="glitter' + late + '">' + draw('<path d="' + tidy(d) + '"/>') + '</div>';
    }
    var sky = '';
    for (var b = 0; b < 8; b++) {
      var wide = between(0.9, 1.6);
      sky += cloud('back', (b + between(0.1, 0.9)) / 8, between(17, 34) * wide, wide);
    }
    for (var f = 0; f < 7; f++) sky += cloud('front', (f + between(0.1, 0.9)) / 7, between(24, 58), between(0.55, 1.1));
    var shore = '156Q90 146 210 151Q360 160 500 150Q650 141 790 153';
    var sand = '';
    for (var k = 0; k < 60; k++) sand += 'M' + [between(10, 750), between(162, 188)] + 'h' + between(0.8, 2.2);
    return (
      '<div class="yard sea">' +
      float('sun', sun[0], sun[1], 0, '<div class="rays">' + draw('<path d="' + tidy(rays) + '"/>') + '</div>' + draw('<circle r="' + size + '"/>')) +
      sky +
      layer('horizon', mountains('range back', 104, 22, 58, 92)) +
      layer('distant', mountains('range', 104, 10, 36, 74)) +
      '<div class="mist"></div><div class="mist late"></div>' +
      draw('<path class="water" d="M-30 104H790V190H-30Z"/>') +
      layer('far', waves(107, 9, 0.8, 16) + waves(111, 13, 1, 22) + swell(118, 58, 1.3, 'a')) +
      layer('middle', swell(126, 84, 2, 'b') + swell(134, 118, 2.9, 'c') + swell(143, 160, 3.8, 'd')) +
      glitter('') +
      glitter(' late') +
      layer('near', '<div class="tide">' + draw('<path class="foam" transform="translate(0 -5)" d="M-30 ' + shore + 'V190H-30Z"/>') + '</div>' + '<div class="tide late">' + draw('<path class="wet" transform="translate(0 -1.5)" d="M-30 ' + shore + 'V190H-30Z"/>') + '</div>' + draw('<path class="sand" transform="translate(0 2)" d="M-30 ' + shore + 'V190H-30Z"/><path class="grain" d="' + tidy(sand) + '"/>') + man(Math.round(between(575, 665)), 180)) +
      '</div>'
    );
  }
  function arrange(within) {
    within.querySelectorAll('[data-place]').forEach(function (el) {
      var place = el.dataset.place.split(' ');
      el.style.left = place[0] + 'px';
      if (el.classList.contains('place')) el.style.transform = 'scale(' + place[1] + ')';
      else el.style.top = place[1] + 'px';
      if (place[2]) el.style.setProperty('--late', place[2] + 's');
      if (place[3]) el.style.setProperty(el.classList.contains('cloud') ? '--at' : '--length', el.classList.contains('cloud') ? place[3] : place[3] + 'px');
    });
  }
  function dance(scene) {
    scene.insertAdjacentHTML('beforeend', dancers());
    scene.classList.add('dance');
    arrange(scene);
  }
  window.multronScene = function (host, light, empty) {
    host.innerHTML = '<div class="stage"><div class="scene">' + (light ? seaside() : graveyard()) + '</div></div>';
    arrange(host);
    if (!light && !empty) dance(host.querySelector('.scene'));
  };

  var DANCE_AFTER = 5000;
  var splash = document.getElementById('splash');
  if (!splash) return;
  if (location.hash) {
    splash.remove();
    return;
  }
  var look = {};
  try {
    look = JSON.parse(localStorage.getItem('mdm-splash') || '{}') || {};
  } catch (e) {
    look = {};
  }
  var light = look.theme ? look.theme === 'light' : matchMedia('(prefers-color-scheme: light)').matches;
  var calm = look.motion ? look.motion === 'off' : matchMedia('(prefers-reduced-motion: reduce)').matches;
  splash.innerHTML = '<div class="picture"></div><div class="bar"><i></i></div><div class="name">Multron Download Manager</div><ul></ul>';
  var texts = look.texts || {};
  var steps = [
    ['interface', 'Loading the interface…'],
    ['list', 'Loading your downloads…'],
    ['window', 'Preparing the window…'],
    ['updates', 'Checking for updates…'],
    ['torrents', 'Starting the torrent engine…']
  ];
  var list = splash.querySelector('ul');
  steps.forEach(function (step, i) {
    var row = document.createElement('li');
    row.dataset.step = step[0];
    row.textContent = typeof texts[step[0]] === 'string' ? texts[step[0]] : step[1];
    if (i === 0) row.className = 'now';
    row.hidden = i > 2;
    list.append(row);
  });
  splash.className = 'splash ' + (light ? 'light ' : '') + (calm ? 'still' : 'moves');
  if (calm) return;
  var picture = splash.querySelector('.picture');
  window.multronScene(picture, light, true);
  if (light) return;
  var scene = picture.querySelector('.scene');
  setTimeout(function () {
    if (scene.isConnected && !scene.closest('.gone')) dance(scene);
  }, DANCE_AFTER);
})();
