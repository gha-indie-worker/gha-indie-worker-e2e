mod capture_map;
use capture_map::*;
fn verify(cap:i32,mask:u64){
    let mut n=0u32;let mut hole=false;let mut ok=(0..=64).contains(&cap);
    for bit in 0..64{
        if ((mask>>bit)&1)!=0{
            if hole||bit>=cap{ok=false;}n+=1;
        }else{hole=true;}
    }
    assert_eq!(valid(cap,mask),ok);
    assert_eq!(next_init(cap,mask),if ok&&n<(cap as u32){Some(n)}else{None});
    assert_eq!(next_drop(cap,mask),if ok{n.checked_sub(1)}else{None});
    assert_eq!(complete(cap,mask),ok&&n==cap as u32);
}
fn main(){
    let mut cases=0;
    for cap in 0..=16{for mask in 0..65536{verify(cap,mask);cases+=1;}}
    for cap in 0..=64{
        let mut mask=0;
        for k in 0..=cap{
            assert_eq!(prefix(k),Some(mask));verify(cap,mask);cases+=1;
            for bit in 0..64{verify(cap,mask^(1u64<<bit));cases+=1;}
            if k<cap{mask|=1u64<<k;}
        }
    }
    for cap in [-1,65,i32::MIN,i32::MAX]{verify(cap,0);verify(cap,u64::MAX);cases+=2;assert_eq!(prefix(cap),None);}
    assert_eq!(cases,1253545);
    println!("CLEANUP_CAPTURE_MAP_PARITY comparisons={cases} invalid_count_controls=4");
}
