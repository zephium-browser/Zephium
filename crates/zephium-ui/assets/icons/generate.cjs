// Writes the Hugeicons (MIT, @hugeicons/core-free-icons) SVGs this crate uses.
// node generate.cjs <path to @hugeicons/core-free-icons>
const fs = require('fs'), path = require('path');
const pkg = process.argv[2];
const names = fs.readFileSync(path.join(__dirname, 'icons.txt'), 'utf8').split(/\s+/).filter(Boolean);
const attr = (k) => k.replace(/[A-Z]/g, (c) => '-' + c.toLowerCase());
for (const name of names) {
  const pascal = name.split('-').map((p) => p[0].toUpperCase() + p.slice(1)).join('') + 'Icon';
  const nodes = require(path.join(pkg, 'dist/cjs', pascal + '.js'));
  const body = nodes.map(([tag, a]) => '<' + tag + Object.entries(a).filter(([k]) => k !== 'key')
    .map(([k, v]) => ` ${attr(k)}="${v}"`).join('') + '/>').join('');
  fs.writeFileSync(path.join(__dirname, name + '.svg'),
    `<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" color="black">${body}</svg>\n`);
}
