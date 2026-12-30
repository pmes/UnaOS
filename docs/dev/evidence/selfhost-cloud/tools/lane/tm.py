import resource,subprocess,sys,time
t=time.time();r=subprocess.call(sys.argv[2:]);w=time.time()-t;u=resource.getrusage(resource.RUSAGE_CHILDREN)
open(sys.argv[1],'w').write(f"plain: exit {r} wall {w:.1f} s, user {u.ru_utime:.1f} system {u.ru_stime:.1f}, largest process {u.ru_maxrss//1024} MiB\n");sys.exit(r)
