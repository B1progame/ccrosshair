"""Soundtrack: synthesised 128 BPM bed plus CC0 one-shots from the sound-effects kit."""
import numpy as np, subprocess, os, wave
SR=48000; DUR=30.0; B=60/128; N=int(SR*DUR)
rng=np.random.default_rng(7)
mix=np.zeros(N); music=np.zeros(N)
def add(buf,t,x,g=1.0):
    i=int(t*SR); 
    if i<0: x=x[-i:]; i=0
    n=min(len(x),N-i)
    if n>0: buf[i:i+n]+=x[:n]*g
def tt(d): return np.arange(int(d*SR))/SR
def kick():
    t=tt(.34); f=45+110*np.exp(-t*30); return np.sin(2*np.pi*np.cumsum(f)/SR)*np.exp(-t*11)
def noise(d): return rng.standard_normal(int(d*SR))
def hp(x,k=1):
    for _ in range(k): x=np.diff(x,prepend=0)*.7
    return x
def lp(x,fc):
    X=np.fft.rfft(x); f=np.fft.rfftfreq(len(x),1/SR); X*=1/(1+(f/fc)**4); return np.fft.irfft(X,len(x))
def clap():
    t=tt(.2); e=np.exp(-t*24)+.6*np.exp(-((t-.012)%0.012)*400)*(t<.04); return lp(hp(noise(.2)),6000)*e
def hat(d=.05): return hp(noise(d),3)*np.exp(-tt(d)*90)
def saw(f,d): t=tt(d); return 2*((t*f)%1)-1
def mid(n): return 440*2**((n-69)/12)
roots=[45,45,41,41,48,43,45,41,48,43,45,41,48,43,45,45]   # one per bar
for bar in range(16):
    t0=bar*4*B; r=roots[bar]
    # pad
    d=4*B; p=sum(saw(mid(r+12+i)*dt,d) for i in (0,3 if r in(45,) else 4,7) for dt in (0.996,1.004))
    env=np.minimum(1,tt(d)/.08)*np.minimum(1,(d-tt(d))/.1)
    add(music,t0,lp(p,1100 if bar>=2 else 500)*env,.028)
    for s in range(16):
        t=t0+s*B/4
        if bar>=1 and bar<15:
            if s%4==0: add(mix,t,kick(),.75)
            if s in(4,12): add(mix,t,clap(),.20)
            if s%2==0 and bar>=2: add(music,t,hat(),.10 if s%4==2 else .045)
            if s%2==1 and 2<=bar<14 and bar%2: add(music,t,hat(.03),.03)
            if s%4==2 or s in(7,15):
                d2=B/2*.95; x=np.sin(2*np.pi*mid(r-12)*tt(d2))+.25*lp(saw(mid(r-12),d2),500)
                add(music,t,x*np.minimum(1,tt(d2)/.005)*np.exp(-tt(d2)*4),.30)
        if 2<=bar<15 and s%2==0:
            n=r+24+[0,7,12,15 if r==45 else 16,12,7,19,12][(s//2)%8]
            d3=.22; x=lp(saw(mid(n),d3),3500)*np.exp(-tt(d3)*16); add(music,t,x,.07); add(music,t+3*B/4,x,.025)
add(mix,15*4*B,kick(),.9)
d=3.0; ch=sum(np.sin(2*np.pi*mid(n)*tt(d))+.3*np.sin(2*np.pi*mid(n+12)*tt(d)) for n in (57,64,69,72,76))
add(music,27.1875,ch*np.exp(-tt(d)*1.1)*np.minimum(1,tt(d)/.01),.05)
def riser(end,d):
    x=hp(noise(d)); t=tt(d); add(music,end-d,x*(t/d)**3,.14)
for e,d in ((1.875,1.4),(3.75,.9),(16.875,.9),(27.1875,1.4)): riser(e,d)
def boom():
    t=tt(1.0); return np.sin(2*np.pi*np.cumsum(38+40*np.exp(-t*8))/SR)*np.exp(-t*4)+lp(noise(1.0),900)*np.exp(-t*9)*.5
for t in (1.875,3.75,27.1875): add(mix,t,boom(),.5)
# duck music under the kick
duck=np.ones(N)
for k in range(4,60):
    i=int(k*B*SR); n=int(.2*SR); duck[i:i+n]*=np.linspace(.35,1,len(duck[i:i+n]))
mix+=music*duck
KIT=os.path.expanduser('~/.claude/skills/sound-effects/sfx/kit/')
def load(n):
    r=subprocess.run(['ffmpeg','-v','error','-i',KIT+n+'.ogg','-f','f32le','-ac','1','-ar',str(SR),'-'],capture_output=True,check=True)
    x=np.frombuffer(r.stdout,np.float32).astype(float); x/=max(1e-6,abs(x).max())
    lead=np.argmax(abs(x)>.08); return x[lead:], int(np.argmax(abs(x[lead:])))/SR
S={n:load(n) for n in ('whoosh','click','pop','impact','tick')}
def fx(n,t,g,peak=False): x,p=S[n]; add(mix,t-(p if peak else 0),x,g)
for t in (3.75,7.5,9.375,11.25,13.125,15.0,16.875,19.6875,21.5625,23.4375,27.1875): fx('whoosh',t,.30,True)
for t in (.47,.94,1.41): fx('tick',t,.4)
for t in (1.875,2.344): fx('impact',t,.45)
for t in (5.156,6.094,11.25+1.406,13.125+.469,13.125+.938,15.0+.469,15.0+1.406,17.813): fx('click',t,.45)
for i in range(4): fx('pop',7.5+i*B/2,.3)
for i in range(3): fx('pop',15.0+.12+i*.156,.22)
for i in range(14): fx('tick',9.55+i*.07,.15)
for i in range(4): fx('pop',21.5625+i*B/2,.26)
for i in range(10): fx('tick',23.52+i*B/2.6,.3)
fx('click',20.3,.4)
mix=np.tanh(mix*1.1)*.85
fade=np.ones(N); n=int(.5*SR); fade[-n:]=np.linspace(1,0,n); mix*=fade
with wave.open('assets/raw.wav','wb') as w:
    w.setnchannels(1); w.setsampwidth(2); w.setframerate(SR); w.writeframes((np.clip(mix,-1,1)*32767).astype(np.int16).tobytes())
subprocess.run(['ffmpeg','-v','error','-y','-i','assets/raw.wav','-af','loudnorm=I=-15:TP=-2:LRA=11','-ar',str(SR),'-ac','2','assets/music.wav'],check=True)
os.remove('assets/raw.wav'); print('ok')
