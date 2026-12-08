import os, json,base64,subprocess,secrets,sys
from pathlib import Path
path=Path(os.environ['RUNNER_TEMP'])/'fixture-signing.p12'
pw=secrets.token_urlsafe(28)
env={**os.environ,'FIXTURE_PASS':pw}
subprocess.run(['keytool','-genkeypair','-keystore',str(path),'-storetype','PKCS12','-storepass:env','FIXTURE_PASS','-alias','mobile','-keyalg','RSA','-keysize','2048','-dname','CN=Emulator fixture','-validity','5'],env=env,check=True)
env['LUNORA_ANDROID_SIGNING']=json.dumps({'password':pw,'p12':base64.b64encode(path.read_bytes()).decode()})
for path in ('mobile15','mobile16'):
    subprocess.run([sys.executable,'tools/android-update/sign-ci.py',sys.argv[1],path+'.apk',path+'-owner.apk'],env=env,check=True)
