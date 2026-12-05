// Actual host-component refinement of two retained execution leases.
// This does not enable concurrent actor-state writes or guest scheduling.
#include "NativeSelectContinuationFence.hpp"
#include "MultiPoolScopedAllocationV1.hpp"
#include <array>
#include <barrier>
#include <latch>
#include <cstdlib>
#include <iostream>
#include <thread>
using Ledger=atto_multi_pool_v1::Ledger<2,3>;
using Fence=oreslang::runtime::NativeSelectContinuationFence<3>;
constexpr Ledger::Counts FULL{4,3};
void require(bool b,const char* why){if(!b){std::cerr<<why<<'\n';std::exit(1);}}
void denied(Ledger& l){
 require(l.used()==FULL,"charge lost before physical free");
 require(!l.reserve({1,std::nullopt}),"pool 0 premature admission");
 require(!l.reserve({std::nullopt,1}),"pool 1 premature admission");
}
struct Backing{
 Ledger& l;Fence& fence;
 unsigned calls=0,frees=0;std::array<void*,2> live{};
 void* allocate(std::size_t n) noexcept{
  denied(l);require(calls<2&&n==(calls==0?4u:3u),"size");
  auto p=std::malloc(n);require(p!=nullptr,"malloc");
  live[calls++]=p;return p;
 }
 void release(void* p) noexcept{
  require(fence.retirement_ready()&&fence.executing()==0,"physical free with live execution");
  denied(l);
  unsigned i=p==live[0]?0:1;require(p&&live[i]==p,"unexpected physical free");
  live[i]=nullptr;std::free(p);++frees;
  denied(l);
 }
};
using Scope=atto_multi_pool_v1::ScopedAllocation<2,3,Backing>;
void run(unsigned first,bool close_early){
 Ledger pool(FULL);Fence fence;Backing b{pool,fence};
 {
  Scope scope(pool,b,{4,3});require(scope.valid(),"scope");
  auto a=fence.register_continuation(1),c=fence.register_continuation(1),q=fence.register_continuation(1);
  require(fence.pending_tickets()==3,"pending capacity");
  std::barrier claimed(3);std::latch finish0(1),finish1(1);
  std::array<Fence::Ticket,2> tickets{a,c};
  auto worker=[&](unsigned i){
   auto lease=fence.try_claim(tickets[i]);require(lease.valid(),"claim");
   auto* p=static_cast<unsigned char*>(scope.data(i));p[0]=static_cast<unsigned char>(41+i);
   claimed.arrive_and_wait();
   (i==0?finish0:finish1).wait();
   require(p[0]==41+i,"last backing access");
   require(lease.close()&&!lease.close(),"duplicate retirement");
  };
  std::thread w0(worker,0),w1(worker,1);
  std::array<std::thread*,2> threads{&w0,&w1};
  claimed.arrive_and_wait();
  require(fence.executing()==2&&fence.pending_tickets()==1,"two concurrent leases");
  require(fence.try_register_continuation(1).status==Fence::AdmissionStatus::capacity_exhausted,"capacity with live executions");
  require(fence.try_advance(1)==Fence::AdvanceStatus::execution_retained,"rollover with active leases");
  require(!fence.try_claim(a).valid()&&!fence.try_claim(c).valid(),"claimed ticket replay");
  denied(pool);
  if(close_early){
   require(fence.close()&&!fence.retirement_ready(),"early STOP readiness");
   require(!q.active()&&!fence.try_claim(q).valid(),"queued cancellation");
  }
  (first==0?finish0:finish1).count_down();threads[first]->join();
  require(fence.executing()==1&&!fence.retirement_ready(),"first retirement must retain second");
  denied(pool);
  if(!close_early){
   require(fence.close()&&!fence.retirement_ready(),"late STOP readiness");
   require(!q.active()&&!fence.try_claim(q).valid(),"queued cancellation after first");
  }
  require(fence.try_register_continuation(1).status==Fence::AdmissionStatus::closed,"post STOP admission");
  (first==0?finish1:finish0).count_down();threads[1-first]->join();
  require(fence.retirement_ready()&&fence.executing()==0,"final retirement");
  require(b.frees==0,"logical readiness must not refund scope");denied(pool);
 }
 require(b.frees==2&&b.live[0]==nullptr&&b.live[1]==nullptr,"physical free census");
 require(pool.used()==Ledger::Counts{0,0},"settlement");
 auto peer=pool.reserve({4,3});require(peer&&pool.acknowledge_reclaim(*peer),"readmission");
 require(pool.used()==Ledger::Counts{0,0},"peer settlement");
}
int main(){
 unsigned cases=0;
 for(unsigned round=0;round<64;++round)for(unsigned i=0;i<2;++i)for(bool early:{false,true}){run(i,early);++cases;}
 require(cases==256,"census");
 std::cout<<"NATIVE_TWO_OWNER_PHYSICAL_PASS cases=256 frees=512\n";
}
