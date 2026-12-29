// Complete bounded history checker for the pinned standalone STOP CAS reference.
#define main stop_cas_reference_main
#include "stop-receipt-reclaim-cas.cpp"
#undef main
#include <unordered_set>
#include <functional>
#include <random>
struct Record { Action action; U epoch; unsigned begin,end; bool ok; };
struct Key { unsigned mask; U word; bool operator==(const Key& k)const{return mask==k.mask&&word==k.word;} };
struct Hash { std::size_t operator()(const Key& k)const{return std::hash<U>{}(k.word)^(std::hash<unsigned>{}(k.mask)<<1);} };
static bool linearizable(State initial,const std::vector<Record>& history,State final,unsigned& explored){
  const unsigned n=history.size();check(n>0&&n<=16,"history size");
  std::vector<unsigned> pred(n,0);std::set<unsigned> timestamps;
  for(unsigned i=0;i<n;i++){check(history[i].begin<history[i].end,"bad interval");check(timestamps.insert(history[i].begin).second&&timestamps.insert(history[i].end).second,"duplicate timestamp");for(unsigned j=0;j<n;j++)if(history[j].end<history[i].begin)pred[i]|=1u<<j;}
  const unsigned full=(1u<<n)-1;std::unordered_set<Key,Hash> dead;
  std::function<bool(unsigned,State)> dfs=[&](unsigned mask,State s){
    if(mask==full)return pack(s)==pack(final);
    Key k{mask,pack(s)};if(dead.count(k))return false;explored++;
    for(unsigned i=0;i<n;i++){unsigned bit=1u<<i;if((mask&bit)||(pred[i]&~mask))continue;
      const auto& e=history[i];State t=s;bool ok=reference(s,e.action,e.epoch,t);
      if(ok!=e.ok)continue;
      if(dfs(mask|bit,ok?t:s))return true;
    }dead.insert(k);return false;
  };return dfs(0,initial);
}
static std::pair<std::vector<Record>,State> run_history(State initial,const std::array<std::array<std::pair<Action,U>,3>,4>& plan){
  Ledger ledger(initial);std::atomic<unsigned> clock{0},ready{0};std::atomic<bool> go{false};std::vector<Record> records(12);
  auto worker=[&](unsigned id){ready.fetch_add(1,std::memory_order_release);while(!go.load(std::memory_order_acquire))std::this_thread::yield();
    for(unsigned j=0;j<3;j++){auto [action,epoch]=plan[id][j];unsigned begin=clock.fetch_add(1,std::memory_order_seq_cst);bool ok=ledger.apply(action,epoch);unsigned end=clock.fetch_add(1,std::memory_order_seq_cst);records[id*3+j]={action,epoch,begin,end,ok};if((id+j)%2==0)std::this_thread::yield();}};
  std::array<std::thread,4> workers{std::thread(worker,0),std::thread(worker,1),std::thread(worker,2),std::thread(worker,3)};
  while(ready.load(std::memory_order_acquire)!=4)std::this_thread::yield();go.store(true,std::memory_order_release);for(auto& t:workers)t.join();
  return {records,ledger.load()};
}
static void controls(){
  unsigned explored=0;State start{},after=start;check(reference(start,{remove0,0},1,after),"control precondition");
  std::vector<Record> dup{{{remove0,0},1,0,3,true},{{remove1,0},1,1,2,true}};
  check(!linearizable(start,dup,after,explored),"duplicate success accepted");
  State freed{4,5,0,0,1,1,1,1},restarted=freed,removed=freed;
  check(reference(freed,{restart,0},1,restarted)&&reference(restarted,{remove0,0},2,removed),"restart control setup");
  // Epoch-2 remove returns before restart is invoked: impossible despite a legal reversed serialization.
  std::vector<Record> inverted{{{remove0,0},2,0,1,true},{{restart,0},1,2,3,true}};
  check(!linearizable(freed,inverted,removed,explored),"real-time inversion accepted");
  std::vector<Record> overlap{{{remove0,0},2,0,3,true},{{restart,0},1,1,2,true}};
  check(linearizable(freed,overlap,removed,explored),"legal overlap rejected");
  std::vector<Record> one{{{remove0,0},1,0,1,true}};
  check(!linearizable(start,one,start,explored),"wrong final state accepted");
  std::vector<Record> stale{{{restart,0},1,0,1,true},{{remove0,0},1,2,3,true}};
  check(!linearizable(freed,stale,removed,explored),"stale epoch accepted");
  std::vector<Record> denied{{{remove0,0},1,0,1,false}};
  check(!linearizable(start,denied,start,explored),"spurious denial accepted");
  std::cout<<"STOP_CAS_HISTORY_CONTROLS rejected=5 accepted=1\n";
}
int main(){
  controls();const auto acts=actions();std::mt19937 rng(0x5a17);
  const std::array<State,6> initial{{State{},State{2,3,1,0,0,0,0,1},State{4,5,1,0,1,1,0,1},State{4,5,0,0,1,1,1,1},State{4,5,0,0,1,1,1,max_epoch},State{0,0,1,1,0,0,0,max_epoch}}};
  unsigned explored=0,successes=0,denials=0,restarts=0,reclaims=0,overlap_pairs=0;
  constexpr unsigned rounds=192;
  for(unsigned round=0;round<rounds;round++){
    State s=initial[round%initial.size()];check(valid(s),"invalid initial");
    std::array<std::array<std::pair<Action,U>,3>,4> plan;
    for(auto& thread:plan)for(auto& cell:thread){Action a=acts[rng()%acts.size()];U e=s.epoch;switch(rng()%4){case 0:e=s.epoch==max_epoch?0:s.epoch+1;break;case 1:e=s.epoch-1;break;default:break;}cell={a,e};}
    // Deliberate contention on terminal authorization and restart, mixed with old/future epochs.
    plan[0][0]={{restart,0},s.epoch};plan[1][0]={{reclaim,0},s.epoch};
    plan[2][0]={{settle0,0},s.epoch};plan[3][0]={{settle1,1},s.epoch};
    plan[0][1]={{remove0,0},s.epoch==max_epoch?0:s.epoch+1};plan[1][1]={{restart,0},s.epoch};
    auto [h,final]=run_history(s,plan);check(valid(final),"invalid final");
    check(linearizable(s,h,final,explored),"nonlinearizable observed history");
    for(unsigned i=0;i<h.size();i++){const auto& a=h[i];if(a.ok){successes++;if(a.action.op==restart)restarts++;if(a.action.op==reclaim)reclaims++;}else denials++;for(unsigned j=i+1;j<h.size();j++)if(a.begin<h[j].end&&h[j].begin<a.end)overlap_pairs++;}
  }
  check(successes>0&&denials>0&&restarts>0&&reclaims>0,"missing required coverage");
  // Actual overlap is scheduler-dependent; the deterministic overlapping control above is mandatory.
  std::cout<<"STOP_CAS_HISTORY_PASS rounds="<<rounds<<" operations="<<rounds*12<<" explored="<<explored<<" successes="<<successes<<" denials="<<denials<<" restarts="<<restarts<<" reclaims="<<reclaims<<" observed_overlap_pairs="<<overlap_pairs<<"\n";
}
