"""Small strict reader for named input files in pinned generator archives."""

import tarfile


def read_member(archive: tarfile.TarFile, name: str | tarfile.TarInfo) -> bytes:
    """Read an exact regular archive member without extracting to the disk."""
    member = archive.getmember(name) if isinstance(name, str) else name
    if not member.isfile():
        raise ValueError(f"Expected a regular source archive member: {member.name}")
    stream = archive.extractfile(member)
    if stream is None:
        raise ValueError(f"Archive member has no payload: {member.name}")
    with stream:
        return stream.read()
