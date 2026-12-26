import http.client
import sys
from urllib.parse import urlsplit

url = urlsplit(sys.argv[1])
client = http.client.HTTPConnection(url.hostname, url.port, timeout=30)
total = 0
for _ in range(1101):
    client.request("GET", url.path)
    response = client.getresponse()
    if response.status != 200:
        raise ValueError(response.status)
    total += len(response.read())
client.close()
print(total)
