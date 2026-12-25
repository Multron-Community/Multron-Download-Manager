export function plantFaults() {
  const FAULTS = {
    contrast: `<p data-css="color:#777;background:#666">hard to read</p>`,
    unnamed: `<button data-css="width:30px;height:30px"></button>`,
    twice: `<i id="same"></i><i id="same"></i>`,
    tiny: `<button title="small" data-css="width:8px;height:8px;padding:0"></button>`,
    native: `<select title="choice" data-css="appearance:auto"><option>one</option></select>`,
    cut: `<div data-css="width:40px;overflow:hidden;white-space:nowrap">a long text that nobody can read to its end</div>`,
    narrow: `<input type="number" title="number" value="123456789" data-css="width:50px">`,
    outside: `<p data-css="margin-left:${innerWidth - 20}px;white-space:nowrap">a text that leaves the window</p>`,
    covered: `<div data-css="position:relative;height:30px"><button title="below" data-css="width:80px;height:30px">below</button><div data-css="position:absolute;inset:0;background:#123"></div></div>`,
    overlap: `<div data-css="display:grid"><span data-css="grid-area:1/1">the first text</span><span data-css="grid-area:1/1">the second text</span></div>`
  };
  const box = document.createElement('div');
  box.innerHTML = Object.values(FAULTS).join('');
  for (const e of box.querySelectorAll('[data-css]')) e.style.cssText = e.dataset.css;
  document.getElementById('app').prepend(box);
  return Object.keys(FAULTS);
}

export function plantScrollFaults() {
  const FAULTS = [
    ['lost', 'beside', `<div data-css="width:200px;overflow:hidden"><div data-css="width:600px"><button data-css="margin-left:400px">nobody finds me</button></div></div>`],
    ['lost', 'above or below', `<div data-css="height:20px;width:200px;overflow:hidden"><p data-css="margin-top:80px">under the edge</p></div>`],
    ['lost', 'before the start', `<div data-css="width:200px;overflow:auto;display:flex;justify-content:center"><button data-css="flex:none;width:90px">left end</button><button data-css="flex:none;width:400px">middle</button><button data-css="flex:none;width:90px">right end</button></div>`],
    ['bar', 'px high', `<div data-scroll-wide data-css="width:200px;overflow-x:auto;scrollbar-width:none"><p data-css="width:600px">wide without a bar</p></div>`],
    ['bar', 'px wide', `<div data-css="width:200px;height:60px;overflow-y:auto;scrollbar-width:none"><p data-css="height:300px">long without a bar</p></div>`],
    ['drift', 'px:', `<div data-css="width:200px;height:60px;overflow:auto"><p data-css="width:230px">a little too wide</p></div>`]
  ];
  const box = document.createElement('div');
  box.innerHTML = FAULTS.map((f) => f[2]).join('');
  for (const e of box.querySelectorAll('[data-css]')) e.style.cssText = e.dataset.css;
  document.getElementById('app').prepend(box);
  return FAULTS.map(([kind, sign]) => [kind, sign]);
}
