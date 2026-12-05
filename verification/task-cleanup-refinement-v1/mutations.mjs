// Mutation controls on disposable copies of the pinned production modules.
// A mutant must compile and run successfully, then produce a differing trace.
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {spawnSync} from 'node:child_process';
import assert from 'node:assert/strict';
import {fileURLToPath} from 'node:url';
const here=path.dirname(fileURLToPath(import.meta.url));
const root=path.resolve(here,'../..');
const tmp=fs.mkdtempSync(path.join(os.tmpdir(),'atto-cleanup-mutants-'));
const rpath='inputs/rs/src/actor_task_lifecycle.rs';
const wpath='inputs/wasm/src/actor-task-lifecycle.mjs';
const controls=[
 ['rs','fifo','(63 - task.cleanup_mask.leading_zeros()) as u8','task.cleanup_mask.trailing_zeros() as u8','2 1 0 2 0 2 8\n'],
 ['wasm','fifo','const ordinal = next_drop(64, task.cleanupMask);','const ordinal = 0;','2 1 0 2 0 2 8\n'],
 ['rs','lost_cleanup','task.cleanup_mask &= !(1u64 << receipt.ordinal);','task.cleanup_mask = 0;','2 1 0 2 0 8\n'],
 ['wasm','lost_cleanup','task.cleanupMask &= ~(1n << BigInt(receipt.ordinal));','task.cleanupMask = 0n;','2 1 0 2 0 8\n'],
 ['rs','quarantine_debt','task.stage = TaskStage::Quarantined;','task.stage = TaskStage::CleanupReady;','2 1 0 10 1 3 8\n'],
 ['wasm','quarantine_debt',"task.stage = 'quarantined';","task.stage = 'cleanup-ready';",'2 1 0 10 1 3 8\n'],
 ['rs','wrong_retirement','if task.stage != TaskStage::Done || task.cleanup_mask != 0 || task.cleanup_receipt.is_some() {','if task.stage != TaskStage::Done && task.stage != TaskStage::CleanupReady {','2 1 8 0\n'],
 ['wasm','wrong_retirement',"if (task.stage !== 'done' || task.cleanupMask !== 0n || task.cleanupReceipt !== null) throw Error('physical task quiescence not proven');","if (task.stage !== 'done' && task.stage !== 'cleanup-ready') throw Error('physical task quiescence not proven');",'2 1 8 0\n'],
];
function run(cmd,args,input){
 const p=spawnSync(cmd,args,{cwd:tmp,input,encoding:'utf8',timeout:60000,maxBuffer:4*1024*1024});
 if(p.error||p.status!==0||p.signal)throw Error(cmd+' did not execute successfully: '+(p.error||p.stderr||p.signal||p.status));
 return p.stdout;
}
function invoke(lang,input){
 const driver=path.join(tmp,'verification/task-cleanup-refinement-v1');
 if(lang==='wasm')return run(process.execPath,[path.join(driver,'trace.mjs'),'wasm'],input);
 const bin=path.join(tmp,'driver');
 run('rustc',['--edition=2021','-C','overflow-checks=yes',path.join(driver,'trace.rs'),'-o',bin]);
 return run(bin,[],input);
}
try{
 fs.mkdirSync(path.join(tmp,'verification'),{recursive:true});
 fs.cpSync(here,path.join(tmp,'verification/task-cleanup-refinement-v1'),{recursive:true});
 fs.cpSync(path.join(root,'inputs'),path.join(tmp,'inputs'),{recursive:true});
 let n=0;
 for(const [lang,name,old,replacement,input] of controls){
  const file=path.join(tmp,lang==='rs'?rpath:wpath);
  const original=fs.readFileSync(file,'utf8');
  assert.equal(original.split(old).length,2,'unique mutation anchor '+lang+'/'+name);
  const expected=run(process.execPath,[path.join(tmp,'verification/task-cleanup-refinement-v1/trace.mjs'),'oracle'],input);
  assert.equal(invoke(lang,input),expected,'unmodified baseline '+lang+'/'+name);
  fs.writeFileSync(file,original.replace(old,replacement));
  try{
   const actual=invoke(lang,input);
   assert.notEqual(actual,expected,'surviving mutant '+lang+'/'+name);
   assert.equal(actual.split('\n').length,expected.split('\n').length,'truncated mutant output');
   console.log('ACTUAL_MUTANT_DETECTED '+lang+' '+name);
   n++;
  }finally{fs.writeFileSync(file,original);}
 }
 assert.equal(n,8);
 console.log('ACTUAL_MUTANTS_8_OF_8');
}finally{fs.rmSync(tmp,{recursive:true,force:true});}
