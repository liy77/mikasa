"""Compatibility entry point for the original social preview command."""
from pathlib import Path
import subprocess
import sys

if __name__ == "__main__":
    script = Path(__file__).with_suffix(".cjs")
    subprocess.run(["node", str(script), *sys.argv[1:]], check=True)
