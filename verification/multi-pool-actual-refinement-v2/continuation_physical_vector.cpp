// Trusted native host adapter: records accepted runtime events, not compiled guest instrumentation.
#include "NativeSelectContinuationFence.hpp"
#include "MultiPoolScopedAllocationV1.hpp"
#include <array>
#include <barrier>
#include <cstdlib>
#include <iostream>
#include <limits>
#include <string_view>
#include <thread>
using Ledger=atto_multi_pool_v1::Ledger<2,3>;
using Fence=oreslang::runtime::NativeSelectContinuationFence<1>;
constexpr auto MAX=std::numeric_limits<std::uint64_t>::max();
constexpr Ledger::Counts FULL{MAX,MAX}, PEER{MAX-4,MAX-3};
void require(bool b,const char* why){if(!b){std::cerr<<why<<'\n';std::exit(1);}}
struct Trace{
 bool first=true;
 void event(const char* op,std::string_view extra={},std::string_view receipt="r"){
  if(!first)std::cout<<",";
  first=false;
  std::cout<<"{\"op\":\""<<op<<"\",\"receipt\":\""<<receipt<<"\""<<extra<<"}";
 }
};
struct Backing{
 Ledger& pool; Trace& trace; unsigned fail; unsigned calls=0,live=0,frees=0;
 std::array<void*,2> ptrs{};
 bool released=false;
 void* allocate(std::size_t n) noexcept{
  require(pool.used()==FULL,"not charged at allocator entry");
  if(calls==0)trace.event("reserve",",\"actor\":\"a\",\"generation\":\"1\",\"charge\":[\"4\",\"3\"]");
  ++calls;
  require(calls<=2&&n==(calls==1?4u:3u),"physical size");
  if(calls==fail){
   trace.event("close",",\"reason\":\"rollback\"");trace.event("release_begin");
   if(live==0){trace.event("release_end");released=true;}
   return nullptr;
  }
  auto p=std::malloc(n);require(p!=nullptr,"unexpected allocation failure");
  ptrs[calls-1]=p;++live;
  trace.event("allocate",calls==1?",\"pool\":0,\"bytes\":\"4\"":",\"pool\":1,\"bytes\":\"3\"");
  return p;
 }
 void release(void* p) noexcept{
  require(pool.used()==FULL,"premature refund before free");
  require(!pool.reserve({1,std::nullopt})&&!pool.reserve({std::nullopt,1}),"premature peer admission");
  trace.event("capacity_denied",",\"charge\":[\"1\",\"0\"]","probe");
  trace.event("capacity_denied",",\"charge\":[\"0\",\"1\"]","probe");
  unsigned i=p==ptrs[0]?0:1;
  require(p==ptrs[i]&&p!=nullptr&&live>0,"unknown physical part");
  ptrs[i]=nullptr;std::free(p);++frees;--live;
  trace.event("free",i==0?",\"pool\":0,\"bytes\":\"4\"":",\"pool\":1,\"bytes\":\"3\"");
  require(pool.used()==FULL,"refund while allocator callback active");
  if(live==0){trace.event("release_end");released=true;}
 }
};
using Scope=atto_multi_pool_v1::ScopedAllocation<2,3,Backing>;
int main(int argc,char** argv){
 require(argc==2,"case required");std::string_view mode=argv[1];
 require(mode=="running"||mode=="queued"||mode=="migrate"||mode=="fail1"||mode=="fail2","unknown case");
 Ledger pool(FULL);Fence fence;Trace t;
 auto peer=pool.reserve({PEER[0],PEER[1]});require(peer.has_value(),"peer reservation");
 Backing b{pool,t,mode=="fail1"?1u:mode=="fail2"?2u:0u};
 std::cout<<"{\"version\":2,\"capacity\":[\"18446744073709551615\",\"18446744073709551615\"],\"events\":[";
 t.event("reserve",",\"actor\":\"peer\",\"generation\":\"18446744073709551615\",\"charge\":[\"18446744073709551611\",\"18446744073709551612\"]","peer");
 {
  Scope scope(pool,b,{4,3});
  if(b.fail){
   require(!scope.valid()&&fence.pending_tickets()==0,"rollback publication");
   require(b.frees==b.fail-1,"rollback free count");
  }else{
   require(scope.valid()&&b.live==2,"physical allocation");
   auto ticket=fence.register_continuation(1);require(ticket.active(),"publication");
   t.event("publish");
   if(mode=="queued"){
    require(fence.close()&&!fence.try_claim(ticket).valid()&&fence.retirement_ready(),"queued close");
    t.event("close",",\"reason\":\"stop\"");
   }else{
    std::barrier claimed(2),finish(2);
    std::thread worker([&]{
     auto lease=fence.try_claim(ticket);require(lease.valid(),"worker claim");
     t.event("claim",",\"epoch\":\"1\",\"carrier\":\"w1\"");
     claimed.arrive_and_wait();finish.arrive_and_wait();
     auto p=static_cast<unsigned char*>(scope.data(0));p[0]=42;require(p[0]==42,"last access");
     require(lease.close()&&!lease.close(),"lease retirement");
     t.event(mode=="migrate"?"suspend":"retire",",\"epoch\":\"1\",\"carrier\":\"w1\"");
    });
    claimed.arrive_and_wait();
    if(mode=="running"){
     require(fence.close()&&!fence.retirement_ready(),"running close");
     require(!fence.try_claim(ticket).valid(),"post-close claim");
     t.event("close",",\"reason\":\"stop\"");
    }
    finish.arrive_and_wait();worker.join();
    if(mode=="migrate"){
     auto next=fence.register_continuation(1);require(!fence.try_claim(ticket).valid(),"stale ticket");
     auto lease=fence.try_claim(next);require(lease.valid(),"second carrier claim");
     t.event("claim",",\"epoch\":\"2\",\"carrier\":\"w2\"");
     require(fence.close()&&!fence.retirement_ready(),"migration close");
     t.event("close",",\"reason\":\"stop\"");
     require(lease.close(),"second carrier retirement");
     t.event("retire",",\"epoch\":\"2\",\"carrier\":\"w2\"");
    }
   }
   require(fence.retirement_ready()&&pool.used()==FULL,"logical versus physical");
   t.event("release_begin");
  }
 }
 require(b.released&&b.live==0&&pool.used()==PEER,"physical release and settlement");
 t.event("settle");
 auto probe=pool.reserve({4,3});require(probe&&pool.acknowledge_reclaim(*probe),"peer readmission");
 t.event("close",",\"reason\":\"rollback\"","peer");
 t.event("release_begin","","peer");t.event("release_end","","peer");
 require(pool.acknowledge_reclaim(*peer)&&pool.used()==Ledger::Counts{0,0},"peer settlement");
 t.event("settle","","peer");
 std::cout<<"]}\n";
}
