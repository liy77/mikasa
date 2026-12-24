# Loopback-only QUIC fixture

The DER files are deliberately public testing credentials, never production
secrets. The test CA and P-256 localhost leaf are valid from 2020-01-01
through 2045-01-01; the leaf has DNS localhost and IP 127.0.0.1 SANs,
serverAuth EKU and digitalSignature KU. The CA has CA=true and cert-signing
usage. The leaf key is PKCS#8, provided solely for local test server setup.
The test CA private signing key is not included. Do not install this CA
into an OS trust store; test code provides it explicitly to Rustls.
