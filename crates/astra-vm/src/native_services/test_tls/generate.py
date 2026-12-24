from datetime import datetime, timezone
from ipaddress import ip_address
from pathlib import Path
from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec
from cryptography.x509.oid import NameOID, ExtendedKeyUsageOID

# Public, deterministic testing keys. Never use for real credentials.
ca_key = ec.derive_private_key(42, ec.SECP256R1())
server_key = ec.derive_private_key(43, ec.SECP256R1())
ca_name = x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, "Mikasa local test CA")])
server_name = x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, "localhost")])
begin = datetime(2020,1,1,tzinfo=timezone.utc)
end = datetime(2099,1,1,tzinfo=timezone.utc)
ca = x509.CertificateBuilder().subject_name(ca_name).issuer_name(ca_name).public_key(ca_key.public_key()).serial_number(1).not_valid_before(begin).not_valid_after(end).add_extension(x509.BasicConstraints(ca=True,path_length=0),critical=True).add_extension(x509.KeyUsage(digital_signature=True,content_commitment=False,key_encipherment=False,data_encipherment=False,key_agreement=False,key_cert_sign=True,crl_sign=True,encipher_only=None,decipher_only=None),critical=True).sign(ca_key, hashes.SHA256())
def leaf(serial, expiry):
    return x509.CertificateBuilder().subject_name(server_name).issuer_name(ca_name).public_key(server_key.public_key()).serial_number(serial).not_valid_before(begin).not_valid_after(expiry).add_extension(x509.BasicConstraints(ca=False,path_length=None),critical=True).add_extension(x509.ExtendedKeyUsage([ExtendedKeyUsageOID.SERVER_AUTH]),critical=False).add_extension(x509.SubjectAlternativeName([x509.DNSName("localhost"),x509.IPAddress(ip_address("127.0.0.1")),x509.IPAddress(ip_address("::1"))]),critical=False).sign(ca_key, hashes.SHA256())
out=Path(__file__).parent
(out/"ca.der").write_bytes(ca.public_bytes(serialization.Encoding.DER))
(out/"server.der").write_bytes(leaf(2,end).public_bytes(serialization.Encoding.DER))
(out/"expired.der").write_bytes(leaf(3,datetime(2021,1,1,tzinfo=timezone.utc)).public_bytes(serialization.Encoding.DER))
(out/"test-only-key.der").write_bytes(server_key.private_bytes(serialization.Encoding.DER,serialization.PrivateFormat.PKCS8,serialization.NoEncryption()))
