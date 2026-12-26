import os,time,sys,tempfile
try: import fcntl
except ImportError: fcntl=None
def flush(fd):  # what Rust's File::sync_all does
    if sys.platform=='darwin': fcntl.fcntl(fd,51)
    else: os.fsync(fd)
d=tempfile.mkdtemp()
for size in (5000,60000):
    for do in (True,False):
        t=[]
        for i in range(150):
            a=time.perf_counter(); p=os.path.join(d,f'{size}{do}{i}')
            with open(p+'.partial','wb',buffering=0) as f:
                f.write(os.urandom(size))
                if do: flush(f.fileno())
            os.replace(p+'.partial',p); t.append((time.perf_counter()-a)*1000)
        t.sort(); print(sys.platform,size,'flushed' if do else 'plain','150 pictures %.0f ms, median %.2f, p95 %.2f'%(sum(t),t[75],t[142]),flush=True)
