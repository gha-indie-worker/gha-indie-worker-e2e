// Actual native host fence + physical backing + ledger. Trusted test adapter;
// no compiled guest, scheduler integration or arbitrary concurrency claim.
#include "MultiPoolScopedAllocationV1.hpp"
#include "NativeSelectContinuationFence.hpp"
#include <atomic>
#include <barrier>
#include <cassert>
#include <cstdlib>
#include <iostream>
#include <thread>
using L=atto_multi_pool_v1::Ledger<2,2>;
using F=oreslang::runtime::NativeSelectContinuationFence<1>;
struct Backing {
 L& pool;
 unsigned calls=0,frees=0,fail=0;
 bool check_charge=true;
 std::barrier<>* entered=nullptr;
 std::barrier<>* proceed=nullptr;
 void* allocate(std::size_t bytes) noexcept {
  assert((pool.used()==L::Counts{4,3}));
  if(++calls==fail)return nullptr;
  return std::malloc(bytes);
 }
 void release(void* p) noexcept {
  if(check_charge)assert((pool.used()==L::Counts{4,3}));
  if(entered&&frees==0){entered->arrive_and_wait();proceed->arrive_and_wait();}
  std::free(p);++frees;
 }
};
using Scope=atto_multi_pool_v1::ScopedAllocation<2,2,Backing>;
static void running_close(){
 L pool({4,3}); F fence; Backing backing{pool};
 std::barrier claimed(2),finish(2),entered(2),proceed(2);
 backing.entered=&entered;backing.proceed=&proceed;
 auto ticket=fence.register_continuation(1);
 std::thread owner([&]{
  {
   Scope scope(pool,backing,{4,3});assert(scope.valid());
   auto lease=fence.try_claim(ticket);assert(lease.valid());
   claimed.arrive_and_wait();finish.arrive_and_wait();
   // Last guest access happens while the original execution loan is retained.
   auto* p=static_cast<unsigned char*>(scope.data(0));p[0]=17;assert(p[0]==17);
   assert(lease.close());assert(!lease.close());
  } // actual free, then credit refund
 });
 claimed.arrive_and_wait();
 assert(fence.close());assert(!fence.retirement_ready());
 assert(!fence.try_claim(ticket).valid());
 assert(!pool.reserve({1,std::nullopt}));
 finish.arrive_and_wait();
 entered.arrive_and_wait(); // release entered, backing still present
 assert(fence.retirement_ready());
 assert((pool.used()==L::Counts{4,3}));
 assert(!pool.reserve({1,std::nullopt}));
 assert(!pool.reserve({std::nullopt,1}));
 proceed.arrive_and_wait();owner.join();
 assert(backing.frees==2);
 assert((pool.used()==L::Counts{0,0}));
 auto peer=pool.reserve({4,3});assert(peer);assert(pool.acknowledge_reclaim(*peer));
}
static void queued_close(){
 L pool({4,3});F fence;Backing backing{pool};
 {Scope scope(pool,backing,{4,3});assert(scope.valid());
  auto ticket=fence.register_continuation(1);assert(fence.close());
  assert(fence.retirement_ready());assert(!fence.try_claim(ticket).valid());
  assert(!pool.reserve({1,std::nullopt}));
 }
 assert(backing.frees==2);assert((pool.used()==L::Counts{}));
}
static void partial_failure(){
 for(unsigned fail=1;fail<=2;fail++){
  L pool({4,3});F fence;Backing backing{pool};backing.fail=fail;
  Scope scope(pool,backing,{4,3});assert(!scope.valid());
  assert(backing.frees==fail-1);assert((pool.used()==L::Counts{}));
  // Test adapter never publishes a ticket for a failed allocation.
  assert(fence.pending_tickets()==0);assert(fence.close());assert(fence.retirement_ready());
 }
}
int main(){
 for(int i=0;i<64;i++){running_close();queued_close();partial_failure();}
 std::cout<<"CONTINUATION_PHYSICAL_BACKING_PASS running=64 queued=64 rollback=128\n";
}
