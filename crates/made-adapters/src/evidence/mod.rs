//! Signing and verifying portable evidence bundles with Ed25519.
//!
//! The domain decides what is signed (the attestation message of a
//! bundle's head) and what a verdict means; this module only does the
//! arithmetic and keeps the seed on disk where only its owner reads it.

mod ed25519_evidence_signer;
mod ed25519_evidence_verifier;
mod evidence_signing_key_file;

pub use ed25519_evidence_signer::Ed25519EvidenceSigner;
pub use ed25519_evidence_verifier::Ed25519EvidenceVerifier;

#[cfg(test)]
mod tests {
    use made_core::ports::{EvidenceSignerPort, EvidenceVerifierPort};
    use made_core::value_objects::{EvidenceSignature, EvidenceSignatureAlgorithm};

    use super::*;

    #[test]
    fn a_signature_verifies_under_its_own_key_and_under_no_other() {
        let signer = Ed25519EvidenceSigner::generate().unwrap();
        let message = b"underpass.made.evidence-bundle.v1 test";
        let signature = signer.sign(message).unwrap();
        assert_eq!(signature.public_key(), signer.public_key());
        assert_eq!(signature.value().len(), 64);

        let verifier = Ed25519EvidenceVerifier;
        assert!(verifier.verify(&signature, message).unwrap());
        assert!(!verifier.verify(&signature, b"another message").unwrap());

        let other = Ed25519EvidenceSigner::generate().unwrap();
        let forged = EvidenceSignature::new(
            EvidenceSignatureAlgorithm::Ed25519,
            other.public_key().to_vec(),
            signature.value().to_vec(),
        )
        .unwrap();
        assert!(!verifier.verify(&forged, message).unwrap());

        let malformed = EvidenceSignature::new(
            EvidenceSignatureAlgorithm::Ed25519,
            vec![1; 5],
            signature.value().to_vec(),
        )
        .unwrap();
        assert!(verifier.verify(&malformed, message).is_err());
    }

    /// RFC 8032, section 7.1, TEST 2. A bundle outlives the version that
    /// signed it, so the same seed must keep giving the same key and the
    /// same signature across upgrades of the Ed25519 implementation.
    #[test]
    fn the_rfc_8032_vector_signs_and_verifies() {
        let seed = [
            0x4c, 0xcd, 0x08, 0x9b, 0x28, 0xff, 0x96, 0xda, 0x9d, 0xb6, 0xc3, 0x46, 0xec, 0x11,
            0x4e, 0x0f, 0x5b, 0x8a, 0x31, 0x9f, 0x35, 0xab, 0xa6, 0x24, 0xda, 0x8c, 0xf6, 0xed,
            0x4f, 0xb8, 0xa6, 0xfb,
        ];
        let expected = EvidenceSignature::parse_hex(
            "ed25519",
            "3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c",
            "92a009a9f0d4cab8720e820b5f642540a2b27b5416503f8fb3762223ebdb69da\
             085ac1e43e15996e458f3613d0f11d8c387b2eaeb4302aeeb00d291612bb0c00",
        )
        .unwrap();

        let signed = Ed25519EvidenceSigner::from_seed(seed)
            .sign(&[0x72])
            .unwrap();
        assert_eq!(signed.public_key(), expected.public_key());
        assert_eq!(signed.value(), expected.value());
        assert!(Ed25519EvidenceVerifier.verify(&expected, &[0x72]).unwrap());
    }

    #[test]
    fn the_seed_file_round_trips_and_is_never_overwritten() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("keys").join("evidence.key");
        let signer = Ed25519EvidenceSigner::generate().unwrap();
        signer.write_seed_file(&path).unwrap();

        let reloaded = Ed25519EvidenceSigner::from_seed_file(&path).unwrap();
        assert_eq!(reloaded.public_key(), signer.public_key());
        assert!(signer.write_seed_file(&path).is_err());

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
            assert!(Ed25519EvidenceSigner::from_seed_file(&path).is_err());
        }
    }
}
