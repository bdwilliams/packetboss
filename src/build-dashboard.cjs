const fs = require('node:fs');
const vm = require('node:vm');
const path = require('node:path');
const template = fs.readFileSync(path.join(__dirname,'dashboard-template.html'),'utf8');
const js = template.match(/<script>\s*([\s\S]+)<\/script>/)[1];
new vm.Script(js);
const parse = vm.runInNewContext(js.slice(js.indexOf('function parse('),js.indexOf('function options('))+'\nparse');
const data = {};
for (const name of fs.readdirSync('outputs').filter(name=>/^(Gaming Network Monitor|ISP Gateway Monitor|Expanded (ICMP|TCP)|Current Route Hops).*\.csv$/.test(name))) {
  const csv = fs.readFileSync('outputs/'+name,'utf8');
  const sourceCount = csv.trim().split(/\r?\n/).length-1;
  if (sourceCount === 0) continue;
  const capture = parse(csv.replace(/^\uFEFF/,''));
  if (!capture) throw Error('Could not parse '+name);
  if (sourceCount !== capture.rows.length) throw Error('Row count mismatch for '+name);
  data[name] = capture;
  console.log(name, capture.rows.length);
}
const seed=JSON.stringify(data).replace(/</g,'\\u003c');
const history = JSON.parse(fs.readFileSync('work/dashboard-history.json','utf8'));
const utilityEntries = fs.readdirSync('work', {withFileTypes:true})
  .filter(entry => entry.isFile() && /^monitor-entry-.*\.json$/.test(entry.name))
  .sort((first, second) => second.name.localeCompare(first.name))
  .map(entry => JSON.parse(fs.readFileSync('work/'+entry.name,'utf8')));
history.unshift(...utilityEntries);
for (const entry of history) {
  if (entry.capture && !fs.existsSync('outputs/'+entry.capture)) throw Error('Missing capture '+entry.capture);
}
fs.writeFileSync('outputs/Connection Monitor Dashboard.html',template
  .replace('__SEED__',()=>seed)
  .replace('__HISTORY__',()=>JSON.stringify(history).replace(/</g,'\\u003c')));
