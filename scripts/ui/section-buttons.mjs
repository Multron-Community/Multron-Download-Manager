const inPage = async () => {
  const side = document.querySelector('.section-switch').closest('aside');
  const isCut = (label) => {
    const words = document.createRange();
    words.selectNodeContents(label);
    return words.getBoundingClientRect().width > label.getBoundingClientRect().width + 0.05;
  };
  const cut = () => [...side.querySelectorAll('[data-fit]')].filter(isCut).map((label) => label.textContent).join(', ');
  const found = [];
  for (const font of ['', 'Verdana, DejaVu Sans']) {
    for (const width of ['', '168px']) {
      document.body.style.fontFamily = font;
      side.style.width = width;
      for (let n = 0; n < 80 && (n < 4 || cut()); n++) await new Promise((r) => setTimeout(r, 25));
      if (cut()) found.push(cut() + (font && ' with a wide font') + (width && ' in a narrow window'));
    }
  }
  document.body.style.fontFamily = side.style.width = '';
  return found.join('; ');
};

export const cutSectionButtons = (evaluate) => evaluate(`(${inPage})()`);
