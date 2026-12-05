// Standalone C++ reference, not production backend code or a lock-free guarantee.
#include <atomic>
#include <array>
#include <cstdint>
#include <cstdlib>
#include <iostream>
#include <set>
#include <thread>
#include <vector>
#include <string>
#include <algorithm>
#include <limits>
using U=std::uint64_t;
constexpr U max_epoch=std::numeric_limits<U>::max()>>11;
enum Op { claim, finish, remove0, remove1, settle0, settle1, abandon, leave, ret0, ret1, reclaim, restart };
struct State {
  unsigned x=0,y=0,live=1,pre=1,a=0,b=0,freed=0; U epoch=1;
};
static void check(bool ok,const char* msg){if(!ok){std::cerr<<msg<<"\n";std::abort();}}
static U pack(State s){return (s.epoch<<11)|U(s.x)|(U(s.y)<<3)|(U(s.live)<<6)|(U(s.pre)<<7)|(U(s.a)<<8)|(U(s.b)<<9)|(U(s.freed)<<10);}
static State unpack(U n){return {unsigned(n&7),unsigned((n>>3)&7),unsigned((n>>6)&1),unsigned((n>>7)&1),unsigned((n>>8)&1),unsigned((n>>9)&1),unsigned((n>>10)&1),n>>11};}
static bool valid(State s){
  if(s.epoch==0||s.epoch>max_epoch||s.x>6||s.y>6||s.live>1||s.pre>1||s.a>1||s.b>1||s.freed>1)return false;
  if(unsigned(s.x==1)+unsigned(s.y==1)+s.pre>s.live)return false;
  if(s.a&&(s.x==0||s.y==0||s.x==2||s.y==2))return false;
  if(s.b&&(s.x==0||s.y==0||s.x==3||s.y==3))return false;
  return !s.freed||(s.a&&s.b&&!s.live&&s.x>=4&&s.y>=4);
}
static unsigned rank(State s){auto weight=[](unsigned x){return x==0?2u:x<4?1u:0u;};return weight(s.x)+weight(s.y)+s.live+s.pre+2-s.a-s.b+1-s.freed;}
struct Action {Op op;unsigned task;};
static std::vector<Action> actions(){std::vector<Action> a;for(int op=claim;op<=restart;++op)for(unsigned t=0;t<(op<=settle1?2u:1u);++t)a.push_back({Op(op),t});return a;}
static bool next(State& s,Action a,U expected,int mutant=0){
  if(expected!=s.epoch&&mutant!=4)return false;
  auto& t=a.task?s.y:s.x;
  switch(a.op){
    case claim:if(t!=0||!s.pre)return false;t=1;s.pre=0;break;
    case finish:if(t!=1)return false;t=4;break;
    case remove0:case remove1:{bool b=a.op==remove1;if(t!=0||(b?s.b:s.a))return false;t=b?3:2;break;}
    case settle0:case settle1:{bool b=a.op==settle1;if(t!=(b?3u:2u)&&!(mutant==2&&(t==2||t==3)))return false;t=b?6:5;break;}
    case abandon:if(!s.pre)return false;s.pre=0;break;
    case leave:if(!s.live||s.pre||s.x==1||s.y==1)return false;s.live=0;break;
    case ret0:case ret1:{bool b=a.op==ret1;auto& f=b?s.b:s.a;unsigned d=b?3:2;if(f||s.x==0||s.y==0||(mutant!=3&&(s.x==d||s.y==d)))return false;f=1;break;}
    case reclaim:if(s.freed||!s.a||!s.b||(mutant!=1&&(s.live||s.x<4||s.y<4)))return false;s.freed=1;break;
    case restart:if(!s.freed||s.epoch==max_epoch)return false;s=State{0,0,1,1,0,0,0,s.epoch+1};break;
  }return true;
}
// Independent declarative transition table, compared over all finite payloads.
static bool reference(State old,Action a,U expected,State& out){
  out=old;if(expected!=old.epoch)return false;
  unsigned v=a.task?old.y:old.x;auto put=[&](unsigned value){if(a.task)out.y=value;else out.x=value;};
  switch(a.op){
    case claim:if(v!=0||old.pre!=1)return false;put(1);out.pre=0;return true;
    case finish:if(v!=1)return false;put(4);return true;
    case remove0:if(v||old.a)return false;put(2);return true;
    case remove1:if(v||old.b)return false;put(3);return true;
    case settle0:if(v!=2)return false;put(5);return true;
    case settle1:if(v!=3)return false;put(6);return true;
    case abandon:if(old.pre!=1)return false;out.pre=0;return true;
    case leave:if(old.live!=1||old.pre||old.x==1||old.y==1)return false;out.live=0;return true;
    case ret0:if(old.a||old.x==0||old.y==0||old.x==2||old.y==2)return false;out.a=1;return true;
    case ret1:if(old.b||old.x==0||old.y==0||old.x==3||old.y==3)return false;out.b=1;return true;
    case reclaim:if(old.freed||!old.a||!old.b||old.live||old.x<4||old.y<4)return false;out.freed=1;return true;
    case restart:if(!old.freed||old.epoch==max_epoch)return false;out={0,0,1,1,0,0,0,old.epoch+1};return true;
  }return false;
}
class Ledger {
  std::atomic<U> word;
public:
  explicit Ledger(State s=State{}):word(pack(s)){}
  State load()const{return unpack(word.load(std::memory_order_acquire));}
  bool apply(Action a,U epoch){
    U observed=word.load(std::memory_order_acquire);
    for(;;){
      State s=unpack(observed);if(!next(s,a,epoch))return false;
      U desired=pack(s);
      if(word.compare_exchange_weak(observed,desired,std::memory_order_acq_rel,std::memory_order_acquire))return true;
    }
  }
};
static bool audit(int mutant,bool report){
  unsigned states=0,attempts=0,enabled=0,stale=0,returned_live=0;
  const auto acts=actions();
  for(U epoch:std::array<U,3>{1,2,max_epoch})for(U payload=0;payload<2048;payload++){
    State s=unpack((epoch<<11)|payload);if(!valid(s))continue;states++;
    check(pack(s)==((epoch<<11)|payload),"roundtrip");
    if(s.a&&s.b&&s.live)returned_live++;
    bool progress=false;
    for(Action a:acts)for(U e:std::array<U,3>{epoch,epoch==1?0:epoch-1,epoch==max_epoch?0:epoch+1}){
      attempts++;State n=s,want=s;bool ok=next(n,a,e,mutant),wanted=reference(s,a,e,want);
      if(ok!=wanted||(ok&&pack(n)!=pack(want)))return false;
      if(e!=epoch){stale++;if(ok)return false;}
      if(!ok){if(pack(n)!=pack(s))return false;continue;}
      enabled++;if(!valid(n))return false;
      if(a.op!=restart){if(rank(n)>=rank(s))return false;progress=true;}
      else if(n.epoch!=s.epoch+1)return false;
    }
    if(!s.freed&&!progress)return false;
    if((rank(s)==0)!=bool(s.freed))return false;
  }
  if(report)std::cout<<"STOP_CAS_EXHAUSTIVE states="<<states<<" attempts="<<attempts<<" enabled="<<enabled<<" stale="<<stale<<" returned_live="<<returned_live<<"\n";
  return true;
}
static void stress(){
  constexpr unsigned rounds=128;unsigned completed=0;
  for(unsigned k=0;k<rounds;k++){
    Ledger l;
    std::atomic<unsigned> ready{0};std::atomic<bool> go{false};
    std::array<std::atomic<unsigned>,2> settled{};for(auto& n:settled)n.store(0);
    std::atomic<unsigned> frees{0};
    auto acts=actions();
    auto worker=[&](unsigned id){
      ready.fetch_add(1,std::memory_order_release);while(!go.load(std::memory_order_acquire))std::this_thread::yield();
      for(unsigned i=0;i<256;i++){
        // Deliberately contend all operations, but restart is separate.
        Action a=acts[(i+id*7+k)%acts.size()];if(a.op==restart)continue;
        if(l.apply(a,1)){if(a.op==finish||a.op==settle0||a.op==settle1)settled[a.task].fetch_add(1);if(a.op==reclaim)frees.fetch_add(1);}
      }
    };
    std::array<std::thread,4> ts{std::thread(worker,0),std::thread(worker,1),std::thread(worker,2),std::thread(worker,3)};
    while(ready.load(std::memory_order_acquire)!=4)std::this_thread::yield();
    go.store(true,std::memory_order_release);for(auto& t:ts)t.join();
    // Deterministic drain after contention, if any, using the same CAS implementation.
    for(unsigned i=0;i<16&&!l.load().freed;i++)for(Action a:acts)if(a.op!=restart&&l.apply(a,1)){if(a.op==finish||a.op==settle0||a.op==settle1)settled[a.task].fetch_add(1);if(a.op==reclaim)frees.fetch_add(1);}
    check(l.load().freed&&valid(l.load()),"not reclaimed");check(settled[0]==1&&settled[1]==1&&frees==1,"duplicate/missing settlement");
    check(l.apply({restart,0},1),"restart");U before=pack(l.load());
    for(Action a:acts)check(!l.apply(a,1),"stale epoch accepted");
    check(pack(l.load())==before&&l.load().epoch==2,"stale operation changed state");completed++;
  }
  Ledger exhausted(State{4,4,0,0,1,1,1,max_epoch});check(!exhausted.apply({restart,0},max_epoch),"wrapped epoch");
  std::cout<<"STOP_CAS_STRESS rounds="<<completed<<" threads=4 exactly_once=true stale_epoch_denied=true exhaustion=true\n";
}
int main(){check(audit(0,true),"baseline");for(int m=1;m<=4;m++){check(!audit(m,false),"mutant survived");std::cout<<"STOP_CAS_MUTANT_DETECTED "<<m<<"\n";}stress();}
