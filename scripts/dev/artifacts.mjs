import {createHash} from 'node:crypto';
import {readFileSync,existsSync,copyFileSync,renameSync,mkdirSync,readdirSync,statSync,unlinkSync} from 'node:fs';
import path from 'node:path';
export function fileDigest(file) {return createHash('sha256').update(readFileSync(file)).digest('hex');}
// WHY: on a clean build the empty sidecar placeholder can land on top of the worker cargo just linked; the linked file stays in deps.
export function refillEmpty(file) {
 if(statSync(file).size>0)return file;
 const {name,ext,dir}=path.parse(file);const stem=name.replaceAll('-','_');const deps=path.join(dir,'deps');
 const linked=(existsSync(deps)?readdirSync(deps):[]).filter(f=>{const p=path.parse(f);return p.ext===ext&&(p.name===stem||new RegExp(`^${stem}-[0-9a-f]+$`).test(p.name));})
  .map(f=>path.join(deps,f)).filter(f=>statSync(f).size>0).sort((x,y)=>statSync(y).mtimeMs-statSync(x).mtimeMs)[0];
 if(linked)copyFileSync(linked,file);
 return file;
}
export function copyChanged(source,dest,knownDigest=null) {
 const srcSize=statSync(source).size;
 if(srcSize===0)throw Error('EMPTY_ARTIFACT: '+source);
 const digest=knownDigest??fileDigest(source);
 if(existsSync(dest)&&statSync(dest).size===srcSize&&fileDigest(dest)===digest)return {digest,copied:false};
 mkdirSync(path.dirname(dest),{recursive:true});
 const pending=dest+'.'+process.pid+'.pending';copyFileSync(source,pending);
 if(statSync(pending).size!==srcSize||fileDigest(pending)!==digest){try{unlinkSync(pending);}catch{}throw Error('ARTIFACT_CHANGED_DURING_COPY');}
 renameSync(pending,dest);
 return {digest,copied:true};
}
