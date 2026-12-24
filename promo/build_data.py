import json, base64, re
d = json.load(open('../rust/crates/core/assets/catalog.json', encoding='utf-8'))
items = [x for x in d if x['family'] != 'Fun / Joke']
# one of each shape first, then spread through the catalog
seen, pick = set(), []
for x in items:
    s = x['style']['shape']
    if s not in seen: seen.add(s); pick.append(x)
step = max(1, len(items)//70)
for x in items[::step]:
    if x not in pick: pick.append(x)
out = [x['style'] for x in pick][:64]
s0 = dict(items[0]['style']); s0['style_id'] = ''
code = 'CCX1.' + base64.urlsafe_b64encode(json.dumps(s0, separators=(',', ':')).encode()).decode().rstrip('=')
open('assets/data.js','w',encoding='utf-8').write('window.STYLES=%s;window.CODE=%s;' % (json.dumps(out), json.dumps(code)))
print(len(out), seen, [s['display_name'] for s in out])
