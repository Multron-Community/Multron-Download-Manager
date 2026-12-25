const accents = ['cyan', 'green', 'orange', 'purple', 'red', 'pink', 'teal', 'gray'].map((id) => [id, { accentColor: id }]);
const own = ['#ffffff', '#000000', '#ffff00', '#0000ff', '#00ff00', '#800000', '#777777'].map((hex) => [`own colour ${hex}`, { accentColor: 'custom', accentCustom: hex }]);

export const LOOKS = [
  ...accents,
  ...own,
  ['darkest', { lightBrightness: -30, darkBrightness: -30 }],
  ['brightest', { lightBrightness: 30, darkBrightness: 30 }],
  ['darkest, orange', { lightBrightness: -30, darkBrightness: -30, accentColor: 'orange' }],
  ['brightest, purple', { lightBrightness: 30, darkBrightness: 30, accentColor: 'purple' }],
  ['no glass, square', { glassEffect: false, roundedCorners: false, hoverGlow: false }],
  ['states in colour', { stateGlow: true, effectsOff: [] }],
  ['grey headings', { headingColor: 'gray' }],
  ['white headings', { headingColor: 'white' }],
  ['own headings', { headingColor: '#0000ff' }],
  ['yellow buttons', { buttonColor: '#ffff00' }],
  ['dark blue buttons', { buttonColor: '#000080' }]
];

export const LOOK_PAGES = ['downloads', 'torrents', 'torrent details', 'stats', 'settings general', 'settings appearance', 'settings cloud', 'settings updates'];
