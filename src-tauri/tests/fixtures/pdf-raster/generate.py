from pathlib import Path
for units, size, name in [(1,b'80 50','two'),(2,b'80 50','user-unit'),(1,b'40000 40000','large'),(1,b'595.2756 841.8898','a4'),(1,b'80 50','transparency'),(1,b'80 50','form'),(1,b'80 50','annotation')]:
 s=b"1 0 0 rg 10 5 10 10 re f\nq /half gs 0 0 1 rg 26 10 4 5 re f Q\n"
 def page(rotation):
  crop = b'0 0 40000 40000' if name == 'large' else b'0 0 595.2756 841.8898' if name == 'a4' else b'10 5 46 23'
  special = b' /Group << /S /Transparency /I true >>' if name == 'transparency' else b' /Annots [<< /Subtype /Text /Rect [10 10 20 20] >>]' if name == 'annotation' else b''
  return b'<< /Type /Page /Parent 2 0 R /MediaBox [0 0 '+size+b'] /CropBox ['+crop+b'] /UserUnit '+str(units).encode()+b' /Rotate '+str(rotation).encode()+b' /Resources << /ExtGState << /half 6 0 R >> >> /Contents 5 0 R'+special+b' >>'
 objects=[b'<< /Type /Catalog /Pages 2 0 R >>',b'<< /Type /Pages /Count 2 /Kids [3 0 R 4 0 R] >>',page(0),page(90),b'<< /Length '+str(len(s)).encode()+b' >>\nstream\n'+s+b'endstream', b'<< /Type /ExtGState /ca 0.5 >>']
 if name == 'form': objects[0]=b'<< /Type /Catalog /Pages 2 0 R /AcroForm << /Fields [] >> >>'
 if name == 'a4': objects[1]=b'<< /Type /Pages /Count 1 /Kids [3 0 R] >>'
 buf=b'%PDF-1.6\n'; offsets=[]
 for i,obj in enumerate(objects,1):
  offsets.append(len(buf)); buf+=f'{i} 0 obj\n'.encode()+obj+b'\nendobj\n'
 xref=len(buf);buf+=f'xref\n0 {len(objects)+1}\n0000000000 65535 f \n'.encode()+b''.join(f'{o:010d} 00000 n \n'.encode() for o in offsets)+f'trailer\n<< /Size {len(objects)+1} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n'.encode()
 Path(__file__).with_name(name+'.pdf').write_bytes(buf)
