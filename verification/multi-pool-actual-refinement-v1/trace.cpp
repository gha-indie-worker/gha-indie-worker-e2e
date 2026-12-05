#include "MultiPoolReservationLedgerV1.hpp"
#include <iostream>
#include <sstream>
#include <string>
#include <optional>
#include <array>
#include <cassert>
using L=atto_multi_pool_v1::Ledger<3,2>;
int main(){
 const auto max=std::numeric_limits<std::uint64_t>::max();
 const std::array<L::Request,7> req={L::Request{},L::Request{0,std::nullopt,std::nullopt},L::Request{max,3,std::nullopt},L::Request{1,0,0},L::Request{std::nullopt,3,std::nullopt},L::Request{1,2,3},L::Request{std::nullopt,1,5}};
 std::ios::sync_with_stdio(false);std::cin.tie(nullptr);
 std::string row;std::uint64_t c=0;
 while(std::getline(std::cin,row)){
  L l({max,4,5}),foreign({max,4,5});
  std::array<std::optional<L::Receipt>,6> handles{};
  std::istringstream line(row);int op;std::size_t j=0;
  while(line>>op){
   assert(j<handles.size());bool ok=false;
   if(op>=0&&op<7){auto receipt=l.reserve(req[static_cast<std::size_t>(op)]);if(receipt){handles[j].emplace(std::move(*receipt));ok=true;}}
   else if(op>=7&&op<13){const auto& h=handles[static_cast<std::size_t>(op-7)];ok=h&&l.acknowledge_reclaim(*h);}
   else if(op>=13&&op<19){const auto& h=handles[static_cast<std::size_t>(op-13)];ok=h&&foreign.acknowledge_reclaim(*h);}
   else if(op==19)ok=true;else std::abort();
   auto used=l.used();
   std::cout<<c<<':'<<j<<':'<<op<<':'<<ok<<':'<<used[0]<<':'<<used[1]<<':'<<used[2]<<'\n';++j;
  }++c;
 }
}
