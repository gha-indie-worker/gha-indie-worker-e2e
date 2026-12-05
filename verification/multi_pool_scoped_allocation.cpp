#include "MultiPoolScopedAllocationV1.hpp"
#include <iostream>
#include <stdexcept>
using namespace atto_multi_pool_v1;
using L=Ledger<3,2>;
void req(bool b){if(!b)throw std::runtime_error("scoped allocation mismatch");}
struct ObservedBacking {
    L& ledger;
    L::Counts expected;
    unsigned fail, attempts=0, frees=0, live=0;
    bool ordered=true;
    void* allocate(std::size_t n) noexcept {
        ordered &= ledger.used()==expected;
        if (++attempts==fail) return nullptr;
        void* p=std::malloc(n);
        if(p) ++live;
        return p;
    }
    void release(void* p) noexcept {
        ordered &= ledger.used()==expected;
        std::free(p); ++frees; --live;
    }
};
int main(){
    unsigned cases=0, success=0, failed=0, denied=0, freed=0;
    // All nonempty subsets, three possible positive sizes, every failure position.
    for(unsigned mask=1;mask<8;++mask)for(unsigned a=1;a<=3;++a)
    for(unsigned b=1;b<=3;++b)for(unsigned c=1;c<=3;++c)for(unsigned fail=0;fail<=3;++fail){
        L l({4,4,4});
        L::Request r{mask&1?std::optional<std::uint64_t>{a}:std::nullopt,
          mask&2?std::optional<std::uint64_t>{b}:std::nullopt,
          mask&4?std::optional<std::uint64_t>{c}:std::nullopt};
        L::Counts d{r[0].value_or(0),r[1].value_or(0),r[2].value_or(0)};
        unsigned selected=unsigned(bool(mask&1))+unsigned(bool(mask&2))+unsigned(bool(mask&4));
        ObservedBacking alloc{l,d,fail};bool ok=fail==0||fail>selected;
        {ScopedAllocation<3,2,ObservedBacking> scope(l,alloc,r);
         req(scope.valid()==ok);
         req(l.used()==(ok?d:L::Counts{}));
         for(unsigned p=0;p<3;++p){req(bool(scope.data(p))==(ok&&d[p]>0));
          if(scope.data(p)){auto* bytes=static_cast<unsigned char*>(scope.data(p));bytes[0]=42;bytes[d[p]-1]=42;req(bytes[0]==42);}}
         req(!scope.data(3));
        }
        req(l.used()==L::Counts{}&&alloc.live==0&&alloc.ordered);
        req(alloc.attempts==(ok?selected:fail));req(alloc.frees==(ok?selected:fail-1));
        freed+=alloc.frees; ++cases;if(ok)++success;else ++failed;
    }
    // Preserve unrelated charge during rollback; deny without allocating.
    {L l({4,4,4});auto peer=l.reserve({2,1,0});req(bool(peer));
     ObservedBacking alloc{l,{4,3,2},2};
     {ScopedAllocation<3,2,ObservedBacking> s(l,alloc,{2,2,2});req(!s.valid());}
     req(alloc.ordered&&alloc.frees==1&&l.used()==L::Counts{2,1,0});
     ObservedBacking no{l,{2,1,0},0};
     {ScopedAllocation<3,2,ObservedBacking> s(l,no,{3,0,0});req(!s.valid());}
     req(no.attempts==0&&l.used()==L::Counts{2,1,0});++denied;
     req(l.acknowledge_reclaim(*peer));}
    {L l({0,0,0});MallocBacking backing;
     {ScopedAllocation<3,2> a(l,backing,{0,std::nullopt,std::nullopt});req(a.valid()&&!a.data(0));
      ScopedAllocation<3,2> b(l,backing,{0,0,0});req(b.valid());
      ScopedAllocation<3,2> c(l,backing,{0,0,0});req(!c.valid());++denied;}
     req(l.used()==L::Counts{});}
    {L l({8,8,8});MallocBacking b;{ScopedAllocation<3,2> a(l,b,{8,8,8});req(a.valid());req(a.data(0)&&a.data(1)&&a.data(2));}req(l.used()==L::Counts{});}
    {L l({8,8,8});MallocBacking b;bool caught=false;
     try{ScopedAllocation<3,2> a(l,b,{8,8,8});req(a.valid());throw 7;}catch(int n){caught=n==7;}
     req(caught&&l.used()==L::Counts{});}
    std::cout<<"SCOPED_ALLOC_PASS cases="<<cases<<" success="<<success<<" rollback="<<failed<<" freed="<<freed<<" denials="<<denied<<'\n';
}
