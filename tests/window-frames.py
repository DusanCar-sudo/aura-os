from pathlib import Path
import runpy

m = runpy.run_path(str(Path(__file__).resolve().parents[1] / 'bin/aura-os-frames'))
area = dict(x=300, y=32, width=1001, height=701)
snap = m['snap']
assert snap(area, (1,1,2,2)).endswith('width 501 px height 351 px, move absolute position 800 382')
assert snap(area, (0,0,1,2)).endswith('width 500 px height 701 px, move absolute position 300 32')
assert snap(area, None) == 'floating disable'
assert len({snap(area, bounds) for _,_,bounds in m['LAYOUTS']}) == 10
win = dict(id=1, visible=True, rect=area, border='normal', deco_rect={'height': 28})
front = dict(win, id=2)
ws = dict(name='1', rect=area, floating_nodes=[win,front])
root = dict(nodes=[dict(current_workspace='1',nodes=[ws])])
assert list(m['frames'](root)) == [(2,1191,4,28,area)]
front['fullscreen_mode'] = 1
assert not list(m['frames'](root))
