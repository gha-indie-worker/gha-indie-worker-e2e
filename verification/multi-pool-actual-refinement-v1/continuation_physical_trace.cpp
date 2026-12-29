// Trusted native host adapter: records accepted runtime events, not compiled guest instrumentation.
#include "NativeSelectContinuationFence.hpp"
#include "MultiPoolScopedAllocationV1.hpp"
#include <array>
#include <barrier>
#include <cstdlib>
#include <iostream>
#include <string_view>
#include <thread>
using Ledger=atto_multi_pool_v1::Ledger<2,2>;
using Fence=oreslang::runtime::NativeSelectContinuationFence<1>;
void require(bool b,const char* why){if(!b){std::cerr<<why<<'\n';std::exit(1);}}
struct Trace{
 bool first=true;
 void event(const char* op,std::string_view extra={}){
  if(!first)std::cout<<",";
  first=false;
  std::cout<<"{\"op\":\""<<op<<"\",\"receipt\":\"r\""<<extra<<"}";
 }
};
struct Backing{
 Ledger& pool; Trace& trace; unsigned fail; unsigned calls=0,live=0,frees=0;
 std::array<void*,2> ptrs{};
 bool released=false;
 void* allocate(std::size_t n) noexcept{
  require(pool.used()==Ledger::Counts{4,3},"not charged at allocator entry");
  if(calls==0)trace.event("reserve",",\"actor\":\"a\",\"generation\":1,\"units\":7");
  ++calls;
  if(calls==fail){
   trace.event("close",",\"reason\":\"rollback\"");trace.event("release_begin");
   if(live==0){trace.event("release_end");released=true;}
   return nullptr;
  }
  auto p=std::malloc(n);require(p!=nullptr,"unexpected allocation failure");
  ptrs[calls-1]=p;++live;
  trace.event("allocate",calls==1?",\"part\":\"p0\"":",\"part\":\"p1\"");
  return p;
 }
 void release(void* p) noexcept{
  require(pool.used()==Ledger::Counts{4,3},"premature refund before free");
  require(!pool.reserve({1,std::nullopt})&&!pool.reserve({std::nullopt,1}),"premature peer admission");
  unsigned i=p==ptrs[0]?0:1;
  require(p==ptrs[i]&&p!=nullptr&&live>0,"unknown physical part");
  ptrs[i]=nullptr;std::free(p);++frees;--live;
  trace.event("free",i==0?",\"part\":\"p0\"":",\"part\":\"p1\"");
  require(pool.used()==Ledger::Counts{4,3},"refund while allocator callback active");
  if(live==0){trace.event("release_end");released=true;}
 }
};
using Scope=atto_multi_pool_v1::ScopedAllocation<2,2,Backing>;
int main(int argc,char** argv){
 require(argc==2,"case required");std::string_view mode=argv[1];
 require(mode=="running"||mode=="queued"||mode=="migrate"||mode=="fail1"||mode=="fail2","unknown case");
 Ledger pool({4,3});Fence fence;Trace t;
 Backing b{pool,t,mode=="fail1"?1u:mode=="fail2"?2u:0u};
 std::cout<<"{\"capacity\":7,\"events\":[";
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
     t.event("claim",",\"epoch\":1,\"carrier\":\"w1\"");
     claimed.arrive_and_wait();finish.arrive_and_wait();
     auto p=static_cast<unsigned char*>(scope.data(0));p[0]=42;require(p[0]==42,"last access");
     require(lease.close()&&!lease.close(),"lease retirement");
     t.event(mode=="migrate"?"suspend":"retire",",\"epoch\":1,\"carrier\":\"w1\"");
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
     t.event("claim",",\"epoch\":2,\"carrier\":\"w2\"");
     require(fence.close()&&!fence.retirement_ready(),"migration close");
     t.event("close",",\"reason\":\"stop\"");
     require(lease.close(),"second carrier retirement");
     t.event("retire",",\"epoch\":2,\"carrier\":\"w2\"");
    }
   }
   require(fence.retirement_ready()&&pool.used()==Ledger::Counts{4,3},"logical versus physical");
   t.event("release_begin");
  }
 }
 require(b.released&&b.live==0&&pool.used()==Ledger::Counts{0,0},"physical release and settlement");
 t.event("settle");
 auto peer=pool.reserve({4,3});require(peer&&pool.acknowledge_reclaim(*peer),"peer readmission");
 std::cout<<"]}\n";
}
