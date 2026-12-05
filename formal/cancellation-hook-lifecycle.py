from collections import deque
from itertools import product
# Two authorities, two registration kinds, two identities per authority.
# status 0=unissued, 1=attached, 2=captured, 3=closed, 4=delivered.
# all transitions atomic; snapshot removes the registration from the map,
# but does not consume active authority. IDs are not reused.
keys=tuple(product(range(2),range(2),range(1,3)))
initial=(0,)*len(keys)
ops=tuple(product(range(4),range(len(keys))))
def step(s,op,mut=None):
    action,i=op; a,k,n=keys[i]; v=s[i]; t=list(s)
    if action==0:
        if not (mut=='reuse-terminal-id' and v in (3,4)) and (v!=0 or any(s[j]!=0 and aa==a and nn==n for j,(aa,kk,nn) in enumerate(keys))):return
        if n==2 and not any(s[j]!=0 and aa==a and nn==1 for j,(aa,kk,nn) in enumerate(keys)):return
        t[i]=1
    elif action==1:
        if v!=1:return
        t[i]=2
    elif action==2:
        if v not in (1,2):return
        t[i]=3
        if mut=='erase-other-authority':
            for j,(aa,kk,nn) in enumerate(keys):
                if aa!=a and kk==k and nn==n and s[j]==1:t[j]=3
    else:
        if v!=2 and not(mut=='deliver-after-close' and v==3) and not(mut=='deliver-attached' and v==1):return
        t[i]=4
    return tuple(t)
def check(s,t,op):
    action,i=op
    if any(s[j]!=t[j] for j in range(len(s)) if j!=i):return 'foreign-mutation'
    if s[i] in (3,4):return 'terminal-reuse'
    if action==3 and s[i]!=2:return 'delivery-without-active-capture'
    return None
def explore(mut=None):
    seen={initial:None};q=deque([initial]);edges=0;attempts=0
    while q:
        s=q.popleft()
        for op in ops:
            attempts+=1;t=step(s,op,mut)
            if t is None:continue
            edges+=1;err=check(s,t,op)
            if err:
                trace=[op];cur=s
                while seen[cur] is not None:
                    cur,prev=seen[cur];trace.append(prev)
                return {'mutant':mut,'violation':err,'trace':[(a,keys[i]) for a,i in reversed(trace)]}
            if t not in seen:seen[t]=(s,op);q.append(t)
    return {'mutant':mut,'states':len(seen),'attempts':attempts,'edges':edges}
if __name__ == '__main__':
    base=explore();print(base)
    if base != {'mutant': None, 'states': 5329, 'attempts': 170528, 'edges': 22484}:
        raise RuntimeError('unexpected baseline')
    expected={'erase-other-authority':'foreign-mutation', 'deliver-after-close':'terminal-reuse',
              'reuse-terminal-id':'terminal-reuse', 'deliver-attached':'delivery-without-active-capture'}
    for m,error in expected.items():
        result=explore(m)
        if result.get('violation')!=error:raise RuntimeError(str(result))
        print(result)
    print('HOOK_LIFECYCLE_ABSTRACT_PASS 5329 states 170528 attempts 22484 edges 4 mutants')
