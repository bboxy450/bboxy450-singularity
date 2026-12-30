# bboxy450-singularity https://github.com/bboxy450/bboxy450-singularity
# SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
# Keep credit attached https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
import pycdlib,io,pathlib
iso=pycdlib.PyCdlib();iso.new(interchange_level=3,vol_ident="cidata",rock_ridge="1.09",joliet=3)
key=pathlib.Path('id.pub').read_text().strip()
for name,content in [('meta-data','instance-id: eden-live-01\nlocal-hostname: builder\n'),('user-data','#cloud-config\nusers:\n  - name: build\n    shell: /bin/bash\n    sudo: ALL=(ALL) NOPASSWD:ALL\n    ssh_authorized_keys:\n      - '+key+'\n')]:
 data=content.encode()
 iso.add_fp(io.BytesIO(data),len(data),iso_path='/'+name.upper().replace('-','_')+'.;1',rr_name=name,joliet_path='/'+name)
iso.write('seed.iso');iso.close()
