/* Host-only, single-threaded key lifetime prototype; not a production ABI.
 * Handles are local bookkeeping, not authentication or wire capabilities.
 * Owner IDs must come from the trusted caller, never an untrusted peer.
 */
#include <openssl/evp.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#define CHECK(x) do { if (!(x)) { fprintf(stderr,"failed line %d\n",__LINE__); exit(1); } } while (0)
enum { OK=0, INVALID=1, FULL=2, PROVIDER=3 };
enum { KEM768=1, KEM1024, DSA65, DSA87 };
typedef struct { uint64_t generation; uint32_t slot; } Handle;
typedef struct { EVP_PKEY *key; uint64_t generation, owner; } Slot;
typedef struct { Slot slots[2]; } Store;
static const char *name(unsigned alg) {
    switch (alg) { case KEM768: return "ML-KEM-768"; case KEM1024: return "ML-KEM-1024";
    case DSA65: return "ML-DSA-65"; case DSA87: return "ML-DSA-87"; default: return NULL; }
}
static int live(const Store *s, uint64_t owner, Handle h) {
    if (!s || !owner || h.slot >= 2 || !h.generation) return 0;
    const Slot *p=&s->slots[h.slot];
    return p->key && p->owner==owner && p->generation==h.generation;
}
static int create(Store *s, uint64_t owner, unsigned alg, Handle *out) {
    const char *n=name(alg);
    if (!s || !owner || !n || !out) return INVALID;
    for (uint32_t i=0;i<2;i++) {
        Slot *p=&s->slots[i];
        if (p->key || p->generation==UINT64_MAX) continue;
        EVP_PKEY *k=EVP_PKEY_Q_keygen(NULL,NULL,n);
        if (!k) return PROVIDER;
        p->generation++; p->owner=owner; p->key=k;
        *out=(Handle){p->generation,i};
        return OK;
    }
    return FULL;
}
static int close_key(Store *s, uint64_t owner, Handle h) {
    if (!live(s,owner,h)) return INVALID;
    Slot *p=&s->slots[h.slot];
    EVP_PKEY_free(p->key); p->key=NULL; p->owner=0;
    return OK;
}
static int unchanged(Handle a, Handle b) { return a.slot==b.slot && a.generation==b.generation; }
int main(void) {
    printf("%s\n",OpenSSL_version(OPENSSL_VERSION));
    unsigned cases=0;
    for (unsigned alg=KEM768;alg<=DSA87;alg++) {
        Store s={0}; Handle a={0},b={0},c={0}, sentinel={99,99},out=sentinel;
        CHECK(create(&s,11,alg,&a)==OK && live(&s,11,a)); cases++;
        CHECK(create(&s,22,alg,&b)==OK && live(&s,22,b)); cases++;
        CHECK(create(&s,33,alg,&out)==FULL && unchanged(out,sentinel)); cases++;
        CHECK(!live(&s,22,a) && close_key(&s,22,a)==INVALID && live(&s,11,a)); cases++;
        CHECK(close_key(&s,11,a)==OK && !live(&s,11,a)); cases++;
        CHECK(close_key(&s,11,a)==INVALID); cases++;
        CHECK(create(&s,11,alg,&c)==OK && c.slot==a.slot && c.generation==a.generation+1); cases++;
        CHECK(!live(&s,11,a) && close_key(&s,11,a)==INVALID && live(&s,11,c)); cases++;
        CHECK(close_key(&s,11,c)==OK && close_key(&s,22,b)==OK); cases++;
        CHECK(create(&s,0,alg,&out)==INVALID && unchanged(out,sentinel)); cases++;
        CHECK(create(&s,11,0,&out)==INVALID && unchanged(out,sentinel)); cases++;
        CHECK(create(&s,11,alg,NULL)==INVALID); cases++;
        CHECK(!live(&s,11,(Handle){1,2}) && !live(&s,11,(Handle){0,0})); cases++;
        /* Test-only seeding at the boundary; production cannot write counters. */
        s.slots[0].generation=UINT64_MAX-1; s.slots[1].generation=UINT64_MAX;
        CHECK(create(&s,11,alg,&a)==OK && a.generation==UINT64_MAX); cases++;
        CHECK(close_key(&s,11,a)==OK && !live(&s,11,a)); cases++;
        CHECK(create(&s,11,alg,&out)==FULL && unchanged(out,sentinel)); cases++;
        CHECK(!s.slots[0].key && !s.slots[1].key); cases++;
        printf("%s key lifetime PASS\n",name(alg));
    }
    CHECK(cases==68); printf("PASS: %u native key lifetime checks\n",cases);
    return 0;
}
