import {createHash} from 'node:crypto';
import {readFileSync,existsSync,copyFileSync,renameSync,mkdirSync,statSync,unlinkSync} from 'node:fs';
import path from 'node:path';
export function fileDigest(file) {return createHash('sha256').update(readFileSync(file)).digest('hex');}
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
