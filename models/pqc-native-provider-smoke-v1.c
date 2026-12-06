/* Host-only OpenSSL EVP qualification. Not an Atto ABI or protocol implementation. */
#include <openssl/evp.h>
#include <openssl/crypto.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define REQUIRE(x) do { if (!(x)) { fprintf(stderr, "failed at line %d\n", __LINE__); exit(1); } } while (0)

static void kem(const char *alg, size_t expected_ct) {
    EVP_PKEY *key = EVP_PKEY_Q_keygen(NULL, NULL, alg);
    EVP_PKEY *wrong = EVP_PKEY_Q_keygen(NULL, NULL, alg);
    REQUIRE(key && wrong);
    EVP_PKEY_CTX *enc = EVP_PKEY_CTX_new_from_pkey(NULL, key, NULL);
    EVP_PKEY_CTX *dec = EVP_PKEY_CTX_new_from_pkey(NULL, key, NULL);
    EVP_PKEY_CTX *other = EVP_PKEY_CTX_new_from_pkey(NULL, wrong, NULL);
    REQUIRE(enc && dec && other);
    REQUIRE(EVP_PKEY_encapsulate_init(enc, NULL) == 1);
    size_t n = 0, a = 0;
    REQUIRE(EVP_PKEY_encapsulate(enc, NULL, &n, NULL, &a) == 1);
    REQUIRE(n == expected_ct && a == 32);
    unsigned char *ct = OPENSSL_malloc(n);
    unsigned char s[32], recovered[32], rejected[32];
    REQUIRE(ct);
    REQUIRE(EVP_PKEY_encapsulate(enc, ct, &n, s, &a) == 1);
    REQUIRE(n == expected_ct && a == sizeof(s));
    REQUIRE(EVP_PKEY_decapsulate_init(dec, NULL) == 1);
    size_t b = sizeof(recovered);
    REQUIRE(EVP_PKEY_decapsulate(dec, recovered, &b, ct, n) == 1);
    REQUIRE(b == sizeof(s) && CRYPTO_memcmp(s, recovered, b) == 0);
    REQUIRE(EVP_PKEY_decapsulate_init(other, NULL) == 1);
    b = sizeof(rejected);
    REQUIRE(EVP_PKEY_decapsulate(other, rejected, &b, ct, n) == 1);
    REQUIRE(b == sizeof(s) && CRYPTO_memcmp(s, rejected, b) != 0);
    b = sizeof(recovered);
    REQUIRE(EVP_PKEY_decapsulate(dec, recovered, &b, ct, n - 1) != 1);
    OPENSSL_cleanse(s, sizeof(s));
    OPENSSL_cleanse(recovered, sizeof(recovered));
    OPENSSL_cleanse(rejected, sizeof(rejected));
    OPENSSL_free(ct);
    EVP_PKEY_CTX_free(other); EVP_PKEY_CTX_free(dec); EVP_PKEY_CTX_free(enc);
    EVP_PKEY_free(wrong); EVP_PKEY_free(key);
    printf("%s native EVP PASS\n", alg);
}

static void dsa(const char *alg, size_t expected_sig) {
    static const unsigned char msg[] = "Atto EVP test v1";
    static const unsigned char changed[] = "Atto EVP test v2";
    EVP_PKEY *key = EVP_PKEY_Q_keygen(NULL, NULL, alg);
    EVP_PKEY *wrong = EVP_PKEY_Q_keygen(NULL, NULL, alg);
    EVP_MD_CTX *sign = EVP_MD_CTX_new(), *verify = EVP_MD_CTX_new();
    REQUIRE(key && wrong && sign && verify);
    REQUIRE(EVP_DigestSignInit_ex(sign, NULL, NULL, NULL, NULL, key, NULL) == 1);
    size_t n = 0;
    REQUIRE(EVP_DigestSign(sign, NULL, &n, msg, sizeof(msg)-1) == 1);
    REQUIRE(n == expected_sig);
    unsigned char *sig = OPENSSL_malloc(n);
    REQUIRE(sig);
    REQUIRE(EVP_DigestSign(sign, sig, &n, msg, sizeof(msg)-1) == 1);
    REQUIRE(n == expected_sig);
    REQUIRE(EVP_MD_CTX_reset(verify) == 1);
    REQUIRE(EVP_DigestVerifyInit_ex(verify, NULL, NULL, NULL, NULL, key, NULL) == 1);
    REQUIRE(EVP_DigestVerify(verify, sig, n, msg, sizeof(msg)-1) == 1);
    REQUIRE(EVP_MD_CTX_reset(verify) == 1);
    REQUIRE(EVP_DigestVerifyInit_ex(verify, NULL, NULL, NULL, NULL, key, NULL) == 1);
    REQUIRE(EVP_DigestVerify(verify, sig, n, changed, sizeof(changed)-1) != 1);
    REQUIRE(EVP_MD_CTX_reset(verify) == 1);
    REQUIRE(EVP_DigestVerifyInit_ex(verify, NULL, NULL, NULL, NULL, wrong, NULL) == 1);
    REQUIRE(EVP_DigestVerify(verify, sig, n, msg, sizeof(msg)-1) != 1);
    REQUIRE(EVP_MD_CTX_reset(verify) == 1);
    REQUIRE(EVP_DigestVerifyInit_ex(verify, NULL, NULL, NULL, NULL, key, NULL) == 1);
    REQUIRE(EVP_DigestVerify(verify, sig, n-1, msg, sizeof(msg)-1) != 1);
    OPENSSL_free(sig); EVP_MD_CTX_free(verify); EVP_MD_CTX_free(sign);
    EVP_PKEY_free(wrong); EVP_PKEY_free(key);
    printf("%s native EVP PASS\n", alg);
}

int main(void) {
    printf("%s\n", OpenSSL_version(OPENSSL_VERSION));
    kem("ML-KEM-768", 1088); kem("ML-KEM-1024", 1568);
    dsa("ML-DSA-65", 3309); dsa("ML-DSA-87", 4627);
    puts("PASS: 4 algorithms, 10 negative controls");
    return 0;
}
